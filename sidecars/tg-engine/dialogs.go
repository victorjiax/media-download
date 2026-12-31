package main

import (
	"context"
	"fmt"
	"strings"

	"github.com/gotd/td/tg"
)

// DialogItem summarizes a joined Telegram channel, supergroup, group, or saved messages chat.
type DialogItem struct {
	ID          int64  `json:"id"`
	AccessHash  int64  `json:"access_hash"`
	PeerType    string `json:"peer_type"` // "channel" | "chat" | "user"
	Title       string `json:"title"`
	Username    string `json:"username,omitempty"`
	IsPrivate   bool   `json:"is_private"`
	IsChannel   bool   `json:"is_channel"`
	IsForum     bool   `json:"is_forum"`
	NoForwards  bool   `json:"no_forwards"` // True for content-protected chats
	MemberCount int    `json:"member_count,omitempty"`
}

// MediaMessage summarizes one Telegram message containing downloadable media.
type MediaMessage struct {
	MessageID  int    `json:"message_id"`
	ChatID     int64  `json:"chat_id"`
	AccessHash int64  `json:"access_hash"`
	PeerType   string `json:"peer_type"`
	Date       int    `json:"date"`
	MediaType  string `json:"media_type"` // "video" | "photo" | "gif" | "document" | "audio"
	FileName   string `json:"file_name"`
	MimeType   string `json:"mime_type,omitempty"`
	SizeBytes  int64  `json:"size_bytes"`
	Duration   int    `json:"duration,omitempty"`
	Width      int    `json:"width,omitempty"`
	Height     int    `json:"height,omitempty"`
	Caption    string `json:"caption,omitempty"`
	GroupedID  int64  `json:"grouped_id,omitempty"`
	HasThumb   bool   `json:"has_thumb"`
}

// ListDialogs fetches joined channels, groups, and saved messages.
func (m *TGManager) ListDialogs(ctx context.Context, limit int) ([]DialogItem, error) {
	_, api, err := m.ensureReady()
	if err != nil {
		return nil, err
	}
	if limit <= 0 || limit > 200 {
		limit = 100
	}

	raw, err := api.MessagesGetDialogs(ctx, &tg.MessagesGetDialogsRequest{
		OffsetPeer: &tg.InputPeerEmpty{},
		Limit:      limit,
	})
	if err != nil {
		return nil, fmt.Errorf("get dialogs failed: %w", err)
	}

	var (
		chats   []tg.ChatClass
		users   []tg.UserClass
		dialogs []tg.DialogClass
	)
	switch d := raw.(type) {
	case *tg.MessagesDialogs:
		chats, users, dialogs = d.Chats, d.Users, d.Dialogs
	case *tg.MessagesDialogsSlice:
		chats, users, dialogs = d.Chats, d.Users, d.Dialogs
	default:
		return []DialogItem{}, nil
	}

	channelMap := make(map[int64]*tg.Channel)
	chatMap := make(map[int64]*tg.Chat)
	userMap := make(map[int64]*tg.User)

	for _, c := range chats {
		switch v := c.(type) {
		case *tg.Channel:
			channelMap[v.ID] = v
		case *tg.Chat:
			chatMap[v.ID] = v
		}
	}
	for _, u := range users {
		if v, ok := u.(*tg.User); ok {
			userMap[v.ID] = v
		}
	}

	result := make([]DialogItem, 0, len(dialogs))
	for _, dlg := range dialogs {
		d, ok := dlg.(*tg.Dialog)
		if !ok {
			continue
		}
		switch p := d.Peer.(type) {
		case *tg.PeerChannel:
			ch, exists := channelMap[p.ChannelID]
			if !exists {
				continue
			}
			result = append(result, DialogItem{
				ID:          ch.ID,
				AccessHash:  ch.AccessHash,
				PeerType:    "channel",
				Title:       ch.Title,
				Username:    ch.Username,
				IsPrivate:   ch.Username == "",
				IsChannel:   ch.Broadcast,
				IsForum:     ch.Forum,
				NoForwards:  ch.Noforwards,
				MemberCount: ch.ParticipantsCount,
			})
		case *tg.PeerChat:
			c, exists := chatMap[p.ChatID]
			if !exists || c.Deactivated {
				continue
			}
			result = append(result, DialogItem{
				ID:          c.ID,
				PeerType:    "chat",
				Title:       c.Title,
				IsPrivate:   true,
				NoForwards:  c.Noforwards,
				MemberCount: c.ParticipantsCount,
			})
		case *tg.PeerUser:
			u, exists := userMap[p.UserID]
			if !exists || !u.Self {
				continue
			}
			result = append(result, DialogItem{
				ID:         u.ID,
				AccessHash: u.AccessHash,
				PeerType:   "user",
				Title:      "Saved Messages",
				Username:   u.Username,
				IsPrivate:  true,
			})
		}
	}

	return result, nil
}

func makeInputPeer(peerType string, id, accessHash int64) tg.InputPeerClass {
	switch peerType {
	case "channel":
		return &tg.InputPeerChannel{ChannelID: id, AccessHash: accessHash}
	case "chat":
		return &tg.InputPeerChat{ChatID: id}
	case "user":
		return &tg.InputPeerUser{UserID: id, AccessHash: accessHash}
	default:
		return &tg.InputPeerChannel{ChannelID: id, AccessHash: accessHash}
	}
}

// ListMessages fetches a paginated page of media messages from a specific chat/channel.
func (m *TGManager) ListMessages(ctx context.Context, peerType string, chatID, accessHash int64, offsetID, limit int, mediaFilter, query string) ([]MediaMessage, int, error) {
	_, api, err := m.ensureReady()
	if err != nil {
		return nil, 0, err
	}
	if limit <= 0 || limit > 100 {
		limit = 50
	}

	peer := makeInputPeer(peerType, chatID, accessHash)
	var raw tg.MessagesMessagesClass

	if query != "" || (mediaFilter != "" && mediaFilter != "all") {
		var filter tg.MessagesFilterClass = &tg.InputMessagesFilterPhotoVideo{}
		switch mediaFilter {
		case "video":
			filter = &tg.InputMessagesFilterVideo{}
		case "photo":
			filter = &tg.InputMessagesFilterPhotos{}
		case "document":
			filter = &tg.InputMessagesFilterDocument{}
		case "gif":
			filter = &tg.InputMessagesFilterGif{}
		case "audio":
			filter = &tg.InputMessagesFilterMusic{}
		}
		raw, err = api.MessagesSearch(ctx, &tg.MessagesSearchRequest{
			Peer:     peer,
			Q:        query,
			Filter:   filter,
			OffsetID: offsetID,
			Limit:    limit,
		})
	} else {
		raw, err = api.MessagesGetHistory(ctx, &tg.MessagesGetHistoryRequest{
			Peer:     peer,
			OffsetID: offsetID,
			Limit:    limit,
		})
	}
	if err != nil {
		return nil, 0, fmt.Errorf("fetch messages failed: %w", err)
	}

	msgs := extractMessageList(raw)
	items := make([]MediaMessage, 0, len(msgs))
	nextOffset := 0
	for _, mc := range msgs {
		msg, ok := mc.(*tg.Message)
		if !ok {
			continue
		}
		nextOffset = msg.ID
		if item, hasMedia := messageToMedia(msg, peerType, chatID, accessHash); hasMedia {
			items = append(items, item)
		}
	}
	return items, nextOffset, nil
}

// ListAllDialogs paginates through main (folder 0) and archived (folder 1) dialogs up to maxTotal
// so private /c/<id> links resolve even for power users with hundreds of channels.
func (m *TGManager) ListAllDialogs(ctx context.Context, maxTotal int) ([]DialogItem, error) {
	_, api, err := m.ensureReady()
	if err != nil {
		return nil, err
	}
	if maxTotal <= 0 {
		maxTotal = 1000
	}

	seen := make(map[string]struct{})
	out := make([]DialogItem, 0, 128)

	for _, folderID := range []int{0, 1} {
		offsetDate := 0
		offsetID := 0
		var offsetPeer tg.InputPeerClass = &tg.InputPeerEmpty{}

		for len(out) < maxTotal {
			req := &tg.MessagesGetDialogsRequest{
				OffsetDate: offsetDate,
				OffsetID:   offsetID,
				OffsetPeer: offsetPeer,
				Limit:      100,
			}
			if folderID == 1 {
				req.SetFolderID(1)
			}
			raw, err := api.MessagesGetDialogs(ctx, req)
			if err != nil {
				break
			}
			pageItems, lastDate, lastID, lastPeer := parseDialogsPage(raw)
			if len(pageItems) == 0 {
				break
			}
			added := 0
			for _, item := range pageItems {
				k := fmt.Sprintf("%s:%d", item.PeerType, item.ID)
				if _, dup := seen[k]; !dup {
					seen[k] = struct{}{}
					out = append(out, item)
					added++
				}
			}
			if len(pageItems) < 100 || added == 0 || lastPeer == nil {
				break
			}
			offsetDate = lastDate
			offsetID = lastID
			offsetPeer = lastPeer
		}
	}
	return out, nil
}

func parseDialogsPage(raw tg.MessagesDialogsClass) ([]DialogItem, int, int, tg.InputPeerClass) {
	var (
		chats   []tg.ChatClass
		users   []tg.UserClass
		dialogs []tg.DialogClass
		msgs    []tg.MessageClass
	)
	switch d := raw.(type) {
	case *tg.MessagesDialogs:
		chats, users, dialogs, msgs = d.Chats, d.Users, d.Dialogs, d.Messages
	case *tg.MessagesDialogsSlice:
		chats, users, dialogs, msgs = d.Chats, d.Users, d.Dialogs, d.Messages
	default:
		return nil, 0, 0, nil
	}

	channelMap := make(map[int64]*tg.Channel)
	chatMap := make(map[int64]*tg.Chat)
	userMap := make(map[int64]*tg.User)
	msgDateMap := make(map[int]int)
	for _, c := range chats {
		switch v := c.(type) {
		case *tg.Channel:
			channelMap[v.ID] = v
		case *tg.Chat:
			chatMap[v.ID] = v
		}
	}
	for _, u := range users {
		if v, ok := u.(*tg.User); ok {
			userMap[v.ID] = v
		}
	}
	for _, mc := range msgs {
		if m, ok := mc.(*tg.Message); ok {
			msgDateMap[m.ID] = m.Date
		}
	}

	result := make([]DialogItem, 0, len(dialogs))
	var lastDate, lastID int
	var lastPeer tg.InputPeerClass
	for _, dlg := range dialogs {
		d, ok := dlg.(*tg.Dialog)
		if !ok {
			continue
		}
		lastID = d.TopMessage
		if dt, ok := msgDateMap[d.TopMessage]; ok {
			lastDate = dt
		}
		switch p := d.Peer.(type) {
		case *tg.PeerChannel:
			ch, exists := channelMap[p.ChannelID]
			if !exists {
				continue
			}
			lastPeer = &tg.InputPeerChannel{ChannelID: ch.ID, AccessHash: ch.AccessHash}
			result = append(result, DialogItem{
				ID:          ch.ID,
				AccessHash:  ch.AccessHash,
				PeerType:    "channel",
				Title:       ch.Title,
				Username:    ch.Username,
				IsPrivate:   ch.Username == "",
				IsChannel:   ch.Broadcast,
				IsForum:     ch.Forum,
				NoForwards:  ch.Noforwards,
				MemberCount: ch.ParticipantsCount,
			})
		case *tg.PeerChat:
			c, exists := chatMap[p.ChatID]
			if !exists || c.Deactivated {
				continue
			}
			lastPeer = &tg.InputPeerChat{ChatID: c.ID}
			result = append(result, DialogItem{
				ID:          c.ID,
				PeerType:    "chat",
				Title:       c.Title,
				IsPrivate:   true,
				NoForwards:  c.Noforwards,
				MemberCount: c.ParticipantsCount,
			})
		case *tg.PeerUser:
			u, exists := userMap[p.UserID]
			if !exists || !u.Self {
				continue
			}
			lastPeer = &tg.InputPeerUser{UserID: u.ID, AccessHash: u.AccessHash}
			result = append(result, DialogItem{
				ID:         u.ID,
				AccessHash: u.AccessHash,
				PeerType:   "user",
				Title:      "Saved Messages",
				Username:   u.Username,
				IsPrivate:  true,
			})
		}
	}
	return result, lastDate, lastID, lastPeer
}

// ResolveLinks resolves one or more Telegram links (including ranges and album expansion) into downloadable MediaMessages.
func (m *TGManager) ResolveLinks(ctx context.Context, rawLinks []string, expandAlbums bool) ([]MediaMessage, error) {
	_, api, err := m.ensureReady()
	if err != nil {
		return nil, err
	}

	// Build complete dialog lookup map (including >200 chats and archived folder) for private /c/<id> links
	dialogs, _ := m.ListAllDialogs(ctx, 1000)
	privateHashMap := make(map[int64]int64, len(dialogs))
	for _, d := range dialogs {
		if d.PeerType == "channel" {
			privateHashMap[d.ID] = d.AccessHash
		}
	}

	results := make([]MediaMessage, 0)
	seen := make(map[string]struct{})

	for _, rawLink := range rawLinks {
		parsed, err := ParseTelegramLink(rawLink)
		if err != nil {
			return nil, fmt.Errorf("parse %q: %w", rawLink, err)
		}

		var channelID, accessHash int64
		if parsed.IsPrivate {
			channelID = parsed.ChannelID
			accessHash = privateHashMap[channelID]
		} else {
			resolved, err := api.ContactsResolveUsername(ctx, &tg.ContactsResolveUsernameRequest{
				Username: parsed.Username,
			})
			if err != nil {
				return nil, fmt.Errorf("resolve @%s failed: %w", parsed.Username, err)
			}
			for _, ch := range resolved.Chats {
				if c, ok := ch.(*tg.Channel); ok {
					channelID = c.ID
					accessHash = c.AccessHash
					break
				}
			}
			if channelID == 0 {
				return nil, fmt.Errorf("could not resolve channel @%s", parsed.Username)
			}
		}

		inputIDs := make([]tg.InputMessageClass, 0, len(parsed.MessageIDs))
		for _, id := range parsed.MessageIDs {
			inputIDs = append(inputIDs, &tg.InputMessageID{ID: id})
		}

		rawMsgs, err := api.ChannelsGetMessages(ctx, &tg.ChannelsGetMessagesRequest{
			Channel: &tg.InputChannel{ChannelID: channelID, AccessHash: accessHash},
			ID:      inputIDs,
		})
		if err != nil {
			return nil, fmt.Errorf("fetch linked messages failed: %w", err)
		}

		fetched := extractMessageList(rawMsgs)
		groupedToExpand := make(map[int64]int) // grouped_id -> anchor msg_id

		for _, mc := range fetched {
			msg, ok := mc.(*tg.Message)
			if !ok {
				continue
			}
			if item, ok := messageToMedia(msg, "channel", channelID, accessHash); ok {
				key := fmt.Sprintf("%d:%d", channelID, item.MessageID)
				if _, dup := seen[key]; !dup {
					seen[key] = struct{}{}
					results = append(results, item)
				}
				if expandAlbums && !parsed.SingleOnly && msg.GroupedID != 0 {
					groupedToExpand[msg.GroupedID] = msg.ID
				}
			}
		}

		// Expand adjacent album messages (±10 IDs around anchor sharing the same GroupedID)
		for gid, anchorID := range groupedToExpand {
			neighborIDs := make([]tg.InputMessageClass, 0, 20)
			for delta := -10; delta <= 10; delta++ {
				nid := anchorID + delta
				if nid <= 0 || nid == anchorID {
					continue
				}
				neighborIDs = append(neighborIDs, &tg.InputMessageID{ID: nid})
			}
			extra, err := api.ChannelsGetMessages(ctx, &tg.ChannelsGetMessagesRequest{
				Channel: &tg.InputChannel{ChannelID: channelID, AccessHash: accessHash},
				ID:      neighborIDs,
			})
			if err != nil {
				continue
			}
			for _, mc := range extractMessageList(extra) {
				msg, ok := mc.(*tg.Message)
				if !ok || msg.GroupedID != gid {
					continue
				}
				if item, ok := messageToMedia(msg, "channel", channelID, accessHash); ok {
					key := fmt.Sprintf("%d:%d", channelID, item.MessageID)
					if _, dup := seen[key]; !dup {
						seen[key] = struct{}{}
						results = append(results, item)
					}
				}
			}
		}
	}

	return results, nil
}

func extractMessageList(raw tg.MessagesMessagesClass) []tg.MessageClass {
	switch m := raw.(type) {
	case *tg.MessagesMessages:
		return m.Messages
	case *tg.MessagesMessagesSlice:
		return m.Messages
	case *tg.MessagesChannelMessages:
		return m.Messages
	default:
		return nil
	}
}

func messageToMedia(msg *tg.Message, peerType string, chatID, accessHash int64) (MediaMessage, bool) {
	if msg.Media == nil {
		return MediaMessage{}, false
	}

	item := MediaMessage{
		MessageID:  msg.ID,
		ChatID:     chatID,
		AccessHash: accessHash,
		PeerType:   peerType,
		Date:       msg.Date,
		Caption:    msg.Message,
		GroupedID:  msg.GroupedID,
	}

	switch media := msg.Media.(type) {
	case *tg.MessageMediaPhoto:
		photo, ok := media.Photo.(*tg.Photo)
		if !ok {
			return MediaMessage{}, false
		}
		item.MediaType = "photo"
		item.FileName = fmt.Sprintf("photo_%d.jpg", msg.ID)
		item.MimeType = "image/jpeg"
		item.HasThumb = len(photo.Sizes) > 0
		for _, sz := range photo.Sizes {
			switch s := sz.(type) {
			case *tg.PhotoSize:
				if int64(s.Size) > item.SizeBytes {
					item.SizeBytes = int64(s.Size)
					item.Width = s.W
					item.Height = s.H
				}
			case *tg.PhotoSizeProgressive:
				if len(s.Sizes) > 0 {
					last := int64(s.Sizes[len(s.Sizes)-1])
					if last > item.SizeBytes {
						item.SizeBytes = last
						item.Width = s.W
						item.Height = s.H
					}
				}
			}
		}
		return item, true

	case *tg.MessageMediaDocument:
		doc, ok := media.Document.(*tg.Document)
		if !ok {
			return MediaMessage{}, false
		}
		item.MediaType = "document"
		item.MimeType = doc.MimeType
		item.SizeBytes = doc.Size
		item.HasThumb = len(doc.Thumbs) > 0

		isAnimated := false
		for _, attr := range doc.Attributes {
			switch a := attr.(type) {
			case *tg.DocumentAttributeFilename:
				item.FileName = a.FileName
			case *tg.DocumentAttributeVideo:
				item.MediaType = "video"
				item.Duration = int(a.Duration)
				item.Width = a.W
				item.Height = a.H
			case *tg.DocumentAttributeAnimated:
				isAnimated = true
			case *tg.DocumentAttributeAudio:
				item.MediaType = "audio"
				item.Duration = a.Duration
			}
		}
		if isAnimated {
			item.MediaType = "gif"
		}
		if item.FileName == "" {
			ext := guessExtFromMime(doc.MimeType)
			item.FileName = fmt.Sprintf("%s_%d%s", item.MediaType, msg.ID, ext)
		}
		return item, true
	default:
		return MediaMessage{}, false
	}
}

func guessExtFromMime(mime string) string {
	m := strings.ToLower(mime)
	switch {
	case strings.Contains(m, "mp4"):
		return ".mp4"
	case strings.Contains(m, "webm"):
		return ".webm"
	case strings.Contains(m, "matroska"), strings.Contains(m, "mkv"):
		return ".mkv"
	case strings.Contains(m, "jpeg"), strings.Contains(m, "jpg"):
		return ".jpg"
	case strings.Contains(m, "png"):
		return ".png"
	case strings.Contains(m, "webp"):
		return ".webp"
	case strings.Contains(m, "mpeg"), strings.Contains(m, "mp3"):
		return ".mp3"
	case strings.Contains(m, "ogg"):
		return ".ogg"
	case strings.Contains(m, "flac"):
		return ".flac"
	case strings.Contains(m, "zip"):
		return ".zip"
	default:
		return ".bin"
	}
}
