package main

import (
	"context"
	"encoding/base64"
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
	MessageID   int    `json:"message_id"`
	ChatID      int64  `json:"chat_id"`
	AccessHash  int64  `json:"access_hash"`
	PeerType    string `json:"peer_type"`
	Date        int    `json:"date"`
	MediaType   string `json:"media_type"` // "video" | "photo" | "gif" | "document" | "audio"
	FileName    string `json:"file_name"`
	MimeType    string `json:"mime_type,omitempty"`
	SizeBytes   int64  `json:"size_bytes"`
	Duration    int    `json:"duration,omitempty"`
	Width       int    `json:"width,omitempty"`
	Height      int    `json:"height,omitempty"`
	Caption     string `json:"caption,omitempty"`
	GroupedID   int64  `json:"grouped_id,omitempty"`
	HasThumb    bool   `json:"has_thumb"`
	ThumbBase64 string `json:"thumb_base64,omitempty"`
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
		item.ThumbBase64 = extractInlineThumbDataURI(photo.Sizes)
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
		item.ThumbBase64 = extractInlineThumbDataURI(doc.Thumbs)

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

// Standard Telegram stripped-thumbnail JPEG header (622 bytes); offsets 164 & 166 store height & width.
var tgStrippedJPEGHeader = []byte{
	0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
	0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x28, 0x1c, 0x1e, 0x23, 0x1e, 0x19, 0x28,
	0x23, 0x21, 0x23, 0x2d, 0x2b, 0x28, 0x30, 0x3c, 0x64, 0x41, 0x3c, 0x37, 0x37, 0x3c, 0x7b, 0x58,
	0x5d, 0x49, 0x64, 0x91, 0x80, 0x99, 0x96, 0x8f, 0x80, 0x8c, 0x8a, 0xa0, 0xb4, 0xe6, 0xc3, 0xa0,
	0xaa, 0xda, 0xad, 0x8a, 0x8c, 0xc8, 0xff, 0xcb, 0xda, 0xee, 0xf5, 0xff, 0xff, 0xff, 0x9b, 0xc1,
	0xff, 0xff, 0xff, 0xfa, 0xff, 0xe6, 0xfd, 0xff, 0xf8, 0xff, 0xdb, 0x00, 0x43, 0x01, 0x2b, 0x2d,
	0x2d, 0x3c, 0x35, 0x3c, 0x76, 0x41, 0x41, 0x76, 0xf8, 0xa5, 0x8c, 0xa5, 0xf8, 0xf8, 0xf8, 0xf8,
	0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8,
	0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8,
	0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xf8, 0xff, 0xc0,
	0x00, 0x11, 0x08, 0x00, 0x00, 0x00, 0x00, 0x03, 0x01, 0x22, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11,
	0x01, 0xff, 0xc4, 0x00, 0x1f, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00,
	0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09,
	0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05,
	0x05, 0x04, 0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
	0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23,
	0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17,
	0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a,
	0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a,
	0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a,
	0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99,
	0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7,
	0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5,
	0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1,
	0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xff, 0xc4, 0x00, 0x1f, 0x01, 0x00, 0x03,
	0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
	0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x11, 0x00,
	0x02, 0x01, 0x02, 0x04, 0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77, 0x00,
	0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13,
	0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15,
	0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26, 0x27,
	0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
	0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
	0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88,
	0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6,
	0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4,
	0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2,
	0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9,
	0xfa, 0xff, 0xda, 0x00, 0x0c, 0x03, 0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00,
}

func expandStrippedJPEG(stripped []byte) []byte {
	if len(stripped) < 3 || stripped[0] != 0x01 {
		return nil
	}
	out := make([]byte, len(tgStrippedJPEGHeader)+len(stripped)-3+2)
	copy(out, tgStrippedJPEGHeader)
	out[164] = stripped[1] // height
	out[166] = stripped[2] // width
	copy(out[len(tgStrippedJPEGHeader):], stripped[3:])
	out[len(out)-2] = 0xff
	out[len(out)-1] = 0xd9
	return out
}

func extractInlineThumbDataURI(sizes []tg.PhotoSizeClass) string {
	var strippedFallback []byte
	for _, sz := range sizes {
		switch s := sz.(type) {
		case *tg.PhotoCachedSize:
			if len(s.Bytes) > 0 {
				return "data:image/jpeg;base64," + base64.StdEncoding.EncodeToString(s.Bytes)
			}
		case *tg.PhotoStrippedSize:
			if len(s.Bytes) >= 3 && s.Bytes[0] == 0x01 {
				strippedFallback = s.Bytes
			}
		}
	}
	if len(strippedFallback) > 0 {
		if jpegBytes := expandStrippedJPEG(strippedFallback); len(jpegBytes) > 0 {
			return "data:image/jpeg;base64," + base64.StdEncoding.EncodeToString(jpegBytes)
		}
	}
	return ""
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
