package main

import (
	"context"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"sync"
	"sync/atomic"
	"time"

	"github.com/gotd/td/telegram/downloader"
	"github.com/gotd/td/tg"
	"github.com/gotd/td/tgerr"
)

const tgChunkSize int64 = 512 * 1024 // 512 KB aligned MTProto chunk size

// DownloadParams configures a single multi-worker Telegram media download.
type DownloadParams struct {
	TaskID       string `json:"task_id"`
	PeerType     string `json:"peer_type"`
	ChatID       int64  `json:"chat_id"`
	AccessHash   int64  `json:"access_hash"`
	MessageID    int    `json:"message_id"`
	OutputPath   string `json:"output_path"`
	Workers      int    `json:"workers"`
	RateLimitBps int64  `json:"rate_limit_bps,omitempty"` // 0 = unlimited
}

// resumeState persists completed 512KB chunk indices so paused 2GB/4GB downloads resume without re-downloading.
type resumeState struct {
	TotalBytes int64        `json:"total_bytes"`
	ChunkSize  int64        `json:"chunk_size"`
	Done       map[int]bool `json:"done"`
}

func loadResumeState(path string, totalBytes int64) *resumeState {
	raw, err := os.ReadFile(path)
	if err != nil {
		return &resumeState{TotalBytes: totalBytes, ChunkSize: tgChunkSize, Done: make(map[int]bool)}
	}
	var st resumeState
	if err := json.Unmarshal(raw, &st); err != nil || st.TotalBytes != totalBytes || st.ChunkSize != tgChunkSize {
		return &resumeState{TotalBytes: totalBytes, ChunkSize: tgChunkSize, Done: make(map[int]bool)}
	}
	if st.Done == nil {
		st.Done = make(map[int]bool)
	}
	return &st
}

func saveResumeState(path string, st *resumeState) {
	b, err := json.Marshal(st)
	if err != nil {
		return
	}
	_ = os.WriteFile(path, b, 0o644)
}

// DownloadMedia refreshes file_reference before downloading, resumes already-downloaded 512KB chunks
// from `.part` + `.mvresume`, handles FILE_MIGRATE cross-DC redirects & chunk retries,
// respects optional bandwidth rate limits, and atomically renames on completion.
func (m *TGManager) DownloadMedia(parentCtx context.Context, p DownloadParams) error {
	client, api, err := m.ensureReady()
	if err != nil {
		return err
	}
	if p.Workers <= 0 {
		p.Workers = 8
	}
	if p.Workers > 16 {
		p.Workers = 16
	}

	ctx, cancel := context.WithCancel(parentCtx)
	m.dlMu.Lock()
	m.dlCancels[p.TaskID] = cancel
	m.dlMu.Unlock()
	defer func() {
		cancel()
		m.dlMu.Lock()
		delete(m.dlCancels, p.TaskID)
		m.dlMu.Unlock()
	}()

	// Step 1: Refresh latest Message to avoid FILE_REFERENCE_EXPIRED in long queues.
	msg, err := m.fetchSingleMessage(ctx, api, p.PeerType, p.ChatID, p.AccessHash, p.MessageID)
	if err != nil {
		return fmt.Errorf("refresh file reference failed: %w", err)
	}

	loc, totalBytes, err := extractFileLocation(msg)
	if err != nil {
		return err
	}

	if err := os.MkdirAll(filepath.Dir(p.OutputPath), 0o755); err != nil {
		return fmt.Errorf("create output directory: %w", err)
	}

	partPath := p.OutputPath + ".part"
	resumePath := p.OutputPath + ".mvresume"

	// Fallback to streaming downloader when totalBytes is unknown (0)
	if totalBytes <= 0 {
		f, err := os.OpenFile(partPath, os.O_CREATE|os.O_RDWR|os.O_TRUNC, 0o644)
		if err != nil {
			return err
		}
		_, dlErr := downloader.NewDownloader().Download(api, loc).Stream(ctx, f)
		_ = f.Close()
		if dlErr != nil {
			return dlErr
		}
		return os.Rename(partPath, p.OutputPath)
	}

	st := loadResumeState(resumePath, totalBytes)
	// Ensure existing .part file exists if we claim resumed chunks
	if _, statErr := os.Stat(partPath); statErr != nil {
		st.Done = make(map[int]bool)
	}

	f, err := os.OpenFile(partPath, os.O_CREATE|os.O_RDWR, 0o644)
	if err != nil {
		return fmt.Errorf("open part file: %w", err)
	}

	numChunks := int((totalBytes + tgChunkSize - 1) / tgChunkSize)
	var downloaded atomic.Int64
	pending := make([]int, 0, numChunks)
	for i := 0; i < numChunks; i++ {
		if st.Done[i] {
			chunkLen := tgChunkSize
			if int64(i+1)*tgChunkSize > totalBytes {
				chunkLen = totalBytes - int64(i)*tgChunkSize
			}
			downloaded.Add(chunkLen)
		} else {
			pending = append(pending, i)
		}
	}

	// Progress reporter (every 350ms)
	stopProgress := make(chan struct{})
	go func() {
		ticker := time.NewTicker(350 * time.Millisecond)
		defer ticker.Stop()
		lastBytes := downloaded.Load()
		lastTick := time.Now()
		for {
			select {
			case <-stopProgress:
				return
			case now := <-ticker.C:
				cur := downloaded.Load()
				dt := now.Sub(lastTick).Seconds()
				speed := float64(0)
				if dt > 0 {
					speed = float64(cur-lastBytes) / dt
				}
				lastBytes = cur
				lastTick = now
				pct := float64(cur) / float64(totalBytes) * 100.0
				if pct > 100 {
					pct = 100
				}
				m.emitter.EmitEvent("progress", map[string]any{
					"task_id":    p.TaskID,
					"downloaded": cur,
					"total":      totalBytes,
					"speed_bps":  int64(speed),
					"percent":    pct,
				})
			}
		}
	}()

	// Multi-worker parallel chunk fetch with true chunk-level resume, DC migration, retries & rate limit
	jobs := make(chan int, len(pending))
	for _, idx := range pending {
		jobs <- idx
	}
	close(jobs)

	var (
		wg       sync.WaitGroup
		stateMu  sync.Mutex
		rateMu   sync.Mutex
		rateNext = time.Now()
		dcMu     sync.Mutex
		activeDC = api
		dcCloser io.Closer
		firstErr error
		errOnce  sync.Once
	)
	workCtx, workCancel := context.WithCancel(ctx)
	defer workCancel()
	defer func() {
		dcMu.Lock()
		if dcCloser != nil {
			_ = dcCloser.Close()
		}
		dcMu.Unlock()
	}()

	workerCount := p.Workers
	if workerCount > len(pending) && len(pending) > 0 {
		workerCount = len(pending)
	}
	if workerCount == 0 {
		workerCount = 1
	}

	getAPI := func() *tg.Client {
		dcMu.Lock()
		defer dcMu.Unlock()
		return activeDC
	}

	migrateDC := func(dcID int) (*tg.Client, error) {
		dcMu.Lock()
		defer dcMu.Unlock()
		if dcCloser != nil {
			return activeDC, nil
		}
		inv, err := client.DC(workCtx, dcID, int64(workerCount))
		if err != nil {
			return nil, fmt.Errorf("connect to DC %d failed: %w", dcID, err)
		}
		dcCloser = inv
		activeDC = tg.NewClient(inv)
		return activeDC, nil
	}

	for w := 0; w < workerCount; w++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for idx := range jobs {
				if workCtx.Err() != nil {
					return
				}
				offset := int64(idx) * tgChunkSize
				limit := int(tgChunkSize)

				// Rate limit pacing if configured
				if p.RateLimitBps > 0 {
					waitDur := time.Duration(float64(tgChunkSize) / float64(p.RateLimitBps) * float64(time.Second))
					rateMu.Lock()
					now := time.Now()
					if rateNext.After(now) {
						sleepFor := rateNext.Sub(now)
						rateNext = rateNext.Add(waitDur)
						rateMu.Unlock()
						select {
						case <-time.After(sleepFor):
						case <-workCtx.Done():
							return
						}
					} else {
						rateNext = now.Add(waitDur)
						rateMu.Unlock()
					}
				}

				var (
					res tg.UploadFileClass
					err error
				)
				for attempt := 0; attempt < 4; attempt++ {
					if workCtx.Err() != nil {
						return
					}
					curAPI := getAPI()
					res, err = curAPI.UploadGetFile(workCtx, &tg.UploadGetFileRequest{
						Location: loc,
						Offset:   offset,
						Limit:    limit,
					})
					if err == nil {
						break
					}
					// Handle FILE_MIGRATE_X transparently by opening target DC connection pool
					if rpcErr, ok := tgerr.As(err); ok && rpcErr.Type == "FILE_MIGRATE" && rpcErr.Argument > 0 {
						if _, mErr := migrateDC(rpcErr.Argument); mErr != nil {
							err = mErr
							break
						}
						continue
					}
					// Handle FLOOD_WAIT_X directly on migrated DC invokers
					if wait, ok := tgerr.AsFloodWait(err); ok && wait <= 45*time.Second {
						select {
						case <-time.After(wait + 500*time.Millisecond):
						case <-workCtx.Done():
							return
						}
						continue
					}
					if errors.Is(err, context.Canceled) {
						break
					}
					// Transient network/timeout backoff retry
					backoff := time.Duration(attempt+1) * 700 * time.Millisecond
					select {
					case <-time.After(backoff):
					case <-workCtx.Done():
						return
					}
				}

				if err != nil {
					errOnce.Do(func() {
						firstErr = err
						workCancel()
					})
					return
				}
				fileChunk, ok := res.(*tg.UploadFile)
				if !ok {
					errOnce.Do(func() {
						firstErr = errors.New("unexpected CDN redirect chunk response")
						workCancel()
					})
					return
				}

				if _, err := f.WriteAt(fileChunk.Bytes, offset); err != nil {
					errOnce.Do(func() {
						firstErr = err
						workCancel()
					})
					return
				}

				downloaded.Add(int64(len(fileChunk.Bytes)))
				stateMu.Lock()
				st.Done[idx] = true
				if len(st.Done)%8 == 0 {
					saveResumeState(resumePath, st)
				}
				stateMu.Unlock()
			}
		}()
	}

	wg.Wait()
	close(stopProgress)
	_ = f.Sync()
	_ = f.Close()

	if firstErr != nil || ctx.Err() != nil {
		// Persist completed chunks bitmap so resuming starts right where it paused
		stateMu.Lock()
		saveResumeState(resumePath, st)
		stateMu.Unlock()
		if errors.Is(ctx.Err(), context.Canceled) || errors.Is(firstErr, context.Canceled) {
			return fmt.Errorf("download canceled")
		}
		return fmt.Errorf("MTProto download failed: %w", firstErr)
	}

	_ = os.Remove(resumePath)
	if err := os.Rename(partPath, p.OutputPath); err != nil {
		return fmt.Errorf("finalize output file: %w", err)
	}

	m.emitter.EmitEvent("progress", map[string]any{
		"task_id":    p.TaskID,
		"downloaded": totalBytes,
		"total":      totalBytes,
		"speed_bps":  0,
		"percent":    100.0,
	})
	return nil
}

// CancelDownload cancels an active download task by ID.
func (m *TGManager) CancelDownload(taskID string) bool {
	m.dlMu.Lock()
	cancel, ok := m.dlCancels[taskID]
	m.dlMu.Unlock()
	if ok {
		cancel()
	}
	return ok
}

// FetchThumbnail retrieves the smallest preview thumbnail for a message as base64 data URI.
func (m *TGManager) FetchThumbnail(ctx context.Context, peerType string, chatID, accessHash int64, msgID int) (string, error) {
	_, api, err := m.ensureReady()
	if err != nil {
		return "", err
	}
	msg, err := m.fetchSingleMessage(ctx, api, peerType, chatID, accessHash, msgID)
	if err != nil {
		return "", err
	}

	var loc tg.InputFileLocationClass
	switch media := msg.Media.(type) {
	case *tg.MessageMediaPhoto:
		if photo, ok := media.Photo.(*tg.Photo); ok && len(photo.Sizes) > 0 {
			thumbType := pickSmallestThumbType(photo.Sizes)
			loc = &tg.InputPhotoFileLocation{
				ID:            photo.ID,
				AccessHash:    photo.AccessHash,
				FileReference: photo.FileReference,
				ThumbSize:     thumbType,
			}
		}
	case *tg.MessageMediaDocument:
		if doc, ok := media.Document.(*tg.Document); ok && len(doc.Thumbs) > 0 {
			thumbType := pickSmallestThumbType(doc.Thumbs)
			loc = &tg.InputDocumentFileLocation{
				ID:            doc.ID,
				AccessHash:    doc.AccessHash,
				FileReference: doc.FileReference,
				ThumbSize:     thumbType,
			}
		}
	}
	if loc == nil {
		return "", errors.New("message has no thumbnail")
	}

	var buf bytesBuffer
	d := downloader.NewDownloader()
	if _, err := d.Download(api, loc).Stream(ctx, &buf); err != nil {
		return "", err
	}
	return "data:image/jpeg;base64," + base64.StdEncoding.EncodeToString(buf.data), nil
}

type bytesBuffer struct {
	data []byte
}

func (b *bytesBuffer) Write(p []byte) (int, error) {
	b.data = append(b.data, p...)
	return len(p), nil
}

var _ io.Writer = (*bytesBuffer)(nil)

func (m *TGManager) fetchSingleMessage(ctx context.Context, api *tg.Client, peerType string, chatID, accessHash int64, msgID int) (*tg.Message, error) {
	var raw tg.MessagesMessagesClass
	var err error
	if peerType == "channel" {
		raw, err = api.ChannelsGetMessages(ctx, &tg.ChannelsGetMessagesRequest{
			Channel: &tg.InputChannel{ChannelID: chatID, AccessHash: accessHash},
			ID:      []tg.InputMessageClass{&tg.InputMessageID{ID: msgID}},
		})
	} else {
		raw, err = api.MessagesGetMessages(ctx, []tg.InputMessageClass{&tg.InputMessageID{ID: msgID}})
	}
	if err != nil {
		return nil, err
	}
	for _, mc := range extractMessageList(raw) {
		if msg, ok := mc.(*tg.Message); ok && msg.ID == msgID {
			return msg, nil
		}
	}
	return nil, fmt.Errorf("message %d not found or deleted", msgID)
}

func extractFileLocation(msg *tg.Message) (tg.InputFileLocationClass, int64, error) {
	if msg.Media == nil {
		return nil, 0, errors.New("message contains no media")
	}
	switch media := msg.Media.(type) {
	case *tg.MessageMediaDocument:
		doc, ok := media.Document.(*tg.Document)
		if !ok {
			return nil, 0, errors.New("document is empty")
		}
		return &tg.InputDocumentFileLocation{
			ID:            doc.ID,
			AccessHash:    doc.AccessHash,
			FileReference: doc.FileReference,
		}, doc.Size, nil

	case *tg.MessageMediaPhoto:
		photo, ok := media.Photo.(*tg.Photo)
		if !ok {
			return nil, 0, errors.New("photo is empty")
		}
		bestType := ""
		var bestSize int64
		for _, sz := range photo.Sizes {
			switch s := sz.(type) {
			case *tg.PhotoSize:
				if int64(s.Size) >= bestSize {
					bestSize = int64(s.Size)
					bestType = s.Type
				}
			case *tg.PhotoSizeProgressive:
				if len(s.Sizes) > 0 {
					last := int64(s.Sizes[len(s.Sizes)-1])
					if last >= bestSize {
						bestSize = last
						bestType = s.Type
					}
				}
			}
		}
		return &tg.InputPhotoFileLocation{
			ID:            photo.ID,
			AccessHash:    photo.AccessHash,
			FileReference: photo.FileReference,
			ThumbSize:     bestType,
		}, bestSize, nil
	default:
		return nil, 0, errors.New("unsupported Telegram media type")
	}
}

func pickSmallestThumbType(sizes []tg.PhotoSizeClass) string {
	for _, sz := range sizes {
		if s, ok := sz.(*tg.PhotoSize); ok && (s.Type == "m" || s.Type == "s") {
			return s.Type
		}
	}
	for _, sz := range sizes {
		if s, ok := sz.(*tg.PhotoSize); ok {
			return s.Type
		}
	}
	return "m"
}
