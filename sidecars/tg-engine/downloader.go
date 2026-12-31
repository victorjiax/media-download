package main

import (
	"context"
	"encoding/base64"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"sync/atomic"
	"time"

	"github.com/gotd/td/telegram/downloader"
	"github.com/gotd/td/tg"
)

// DownloadParams configures a single multi-worker Telegram media download.
type DownloadParams struct {
	TaskID     string `json:"task_id"`
	PeerType   string `json:"peer_type"`
	ChatID     int64  `json:"chat_id"`
	AccessHash int64  `json:"access_hash"`
	MessageID  int    `json:"message_id"`
	OutputPath string `json:"output_path"`
	Workers    int    `json:"workers"`
}

// progressWriterAt tracks parallel random-access chunk writes and periodically emits speed/progress events.
type progressWriterAt struct {
	file       *os.File
	downloaded atomic.Int64
	total      int64
}

func (p *progressWriterAt) WriteAt(b []byte, off int64) (int, error) {
	n, err := p.file.WriteAt(b, off)
	if n > 0 {
		p.downloaded.Add(int64(n))
	}
	return n, err
}

// DownloadMedia refreshes the message's file_reference immediately before downloading,
// streams chunks concurrently into <output_path>.part, and atomically renames on completion.
func (m *TGManager) DownloadMedia(parentCtx context.Context, p DownloadParams) error {
	_, api, err := m.ensureReady()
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

	// Step 1: Refresh latest Message from Telegram to avoid FILE_REFERENCE_EXPIRED in long queues.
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
	f, err := os.OpenFile(partPath, os.O_CREATE|os.O_RDWR|os.O_TRUNC, 0o644)
	if err != nil {
		return fmt.Errorf("open part file: %w", err)
	}

	tracker := &progressWriterAt{file: f, total: totalBytes}
	stopProgress := make(chan struct{})

	// Step 2: Background progress reporter (every 350ms)
	go func() {
		ticker := time.NewTicker(350 * time.Millisecond)
		defer ticker.Stop()
		var lastBytes int64
		lastTick := time.Now()
		for {
			select {
			case <-stopProgress:
				return
			case now := <-ticker.C:
				cur := tracker.downloaded.Load()
				dt := now.Sub(lastTick).Seconds()
				speed := float64(0)
				if dt > 0 {
					speed = float64(cur-lastBytes) / dt
				}
				lastBytes = cur
				lastTick = now
				pct := float64(0)
				if totalBytes > 0 {
					pct = float64(cur) / float64(totalBytes) * 100.0
					if pct > 100 {
						pct = 100
					}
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

	// Step 3: Multi-worker parallel MTProto download (512KB chunk size)
	d := downloader.NewDownloader().WithPartSize(512 * 1024)
	_, dlErr := d.Download(api, loc).WithThreads(p.Workers).Parallel(ctx, tracker)
	close(stopProgress)
	_ = f.Sync()
	_ = f.Close()

	if dlErr != nil {
		if errors.Is(dlErr, context.Canceled) {
			return fmt.Errorf("download canceled")
		}
		return fmt.Errorf("MTProto download failed: %w", dlErr)
	}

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
