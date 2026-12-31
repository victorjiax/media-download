package main

import (
	"bufio"
	"context"
	"encoding/json"
	"os"
	"strings"
	"sync"
)

const sidecarVersion = "1.0.0"

func main() {
	emitter := NewEmitter(os.Stdout)
	mgr := NewTGManager(emitter)

	scanner := bufio.NewScanner(os.Stdin)
	// Allow large JSON requests (e.g. batch link lists) up to 4MB
	scanner.Buffer(make([]byte, 64*1024), 4*1024*1024)

	var wg sync.WaitGroup
	for scanner.Scan() {
		line := strings.TrimSpace(scanner.Text())
		if line == "" {
			continue
		}
		var req RPCRequest
		if err := json.Unmarshal([]byte(line), &req); err != nil {
			emitter.SendError("", "invalid JSON request: "+err.Error())
			continue
		}
		// Dispatch each request concurrently so long downloads never block status/cancel calls.
		wg.Add(1)
		go func(r RPCRequest) {
			defer wg.Done()
			handleRequest(mgr, emitter, r)
		}(req)
	}
	wg.Wait()
}

func handleRequest(mgr *TGManager, emitter *Emitter, req RPCRequest) {
	ctx := context.Background()

	switch req.Method {
	case "ping":
		emitter.SendOK(req.ID, map[string]any{
			"name":     "mediavault-tg-engine",
			"version":  sidecarVersion,
			"protocol": "MTProto v2 (gotd/td)",
		})

	case "connect":
		var cfg AuthConfig
		if err := json.Unmarshal(req.Params, &cfg); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		if err := mgr.Connect(cfg); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		info, err := mgr.AuthStatus(ctx)
		if err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		emitter.SendOK(req.ID, info)

	case "auth_status":
		info, err := mgr.AuthStatus(ctx)
		if err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		emitter.SendOK(req.ID, info)

	case "auth_start_phone":
		var p struct {
			AuthConfig
			Phone string `json:"phone"`
		}
		if err := json.Unmarshal(req.Params, &p); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		if err := mgr.StartPhoneAuth(ctx, p.AuthConfig, p.Phone); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		emitter.SendOK(req.ID, map[string]any{"code_sent": true})

	case "auth_verify_code":
		var p struct {
			Code string `json:"code"`
		}
		if err := json.Unmarshal(req.Params, &p); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		info, needPassword, err := mgr.VerifyPhoneCode(ctx, p.Code)
		if err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		emitter.SendOK(req.ID, map[string]any{
			"need_password": needPassword,
			"user":          info,
		})

	case "auth_verify_password":
		var p struct {
			Password string `json:"password"`
		}
		if err := json.Unmarshal(req.Params, &p); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		info, err := mgr.VerifyPassword(ctx, p.Password)
		if err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		emitter.SendOK(req.ID, info)

	case "auth_start_qr":
		var cfg AuthConfig
		if err := json.Unmarshal(req.Params, &cfg); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		if err := mgr.StartQRAuth(ctx, cfg); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		emitter.SendOK(req.ID, map[string]any{"started": true})

	case "auth_logout":
		if err := mgr.Logout(ctx); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		emitter.SendOK(req.ID, map[string]any{"logged_out": true})

	case "list_dialogs":
		var p struct {
			Limit int `json:"limit"`
		}
		_ = json.Unmarshal(req.Params, &p)
		if p.Limit <= 0 {
			p.Limit = 300
		}
		dialogs, err := mgr.ListAllDialogs(ctx, p.Limit)
		if err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		emitter.SendOK(req.ID, dialogs)

	case "list_messages":
		var p struct {
			PeerType    string `json:"peer_type"`
			ChatID      int64  `json:"chat_id"`
			AccessHash  int64  `json:"access_hash"`
			OffsetID    int    `json:"offset_id"`
			Limit       int    `json:"limit"`
			MediaFilter string `json:"media_filter"`
			Query       string `json:"query"`
		}
		if err := json.Unmarshal(req.Params, &p); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		items, nextOffset, err := mgr.ListMessages(ctx, p.PeerType, p.ChatID, p.AccessHash, p.OffsetID, p.Limit, p.MediaFilter, p.Query)
		if err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		emitter.SendOK(req.ID, map[string]any{
			"items":       items,
			"next_offset": nextOffset,
		})

	case "resolve_links":
		var p struct {
			Links        []string `json:"links"`
			ExpandAlbums bool     `json:"expand_albums"`
		}
		if err := json.Unmarshal(req.Params, &p); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		items, err := mgr.ResolveLinks(ctx, p.Links, p.ExpandAlbums)
		if err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		emitter.SendOK(req.ID, items)

	case "parse_link_syntax":
		var p struct {
			Links []string `json:"links"`
		}
		if err := json.Unmarshal(req.Params, &p); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		parsed := make([]*ParsedLink, 0, len(p.Links))
		for _, l := range p.Links {
			pl, err := ParseTelegramLink(l)
			if err != nil {
				emitter.SendError(req.ID, err.Error())
				return
			}
			parsed = append(parsed, pl)
		}
		emitter.SendOK(req.ID, parsed)

	case "download_media":
		var p DownloadParams
		if err := json.Unmarshal(req.Params, &p); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		if err := mgr.DownloadMedia(ctx, p); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		emitter.SendOK(req.ID, map[string]any{"task_id": p.TaskID, "output_path": p.OutputPath})

	case "cancel_download":
		var p struct {
			TaskID string `json:"task_id"`
		}
		if err := json.Unmarshal(req.Params, &p); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		emitter.SendOK(req.ID, map[string]any{"canceled": mgr.CancelDownload(p.TaskID)})

	case "fetch_thumbnail":
		var p struct {
			PeerType   string `json:"peer_type"`
			ChatID     int64  `json:"chat_id"`
			AccessHash int64  `json:"access_hash"`
			MessageID  int    `json:"message_id"`
		}
		if err := json.Unmarshal(req.Params, &p); err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		uri, err := mgr.FetchThumbnail(ctx, p.PeerType, p.ChatID, p.AccessHash, p.MessageID)
		if err != nil {
			emitter.SendError(req.ID, err.Error())
			return
		}
		emitter.SendOK(req.ID, map[string]any{"data_uri": uri})

	default:
		emitter.SendError(req.ID, "unknown RPC method: "+req.Method)
	}
}
