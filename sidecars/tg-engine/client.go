package main

import (
	"context"
	"encoding/base64"
	"errors"
	"fmt"
	"net"
	"net/url"
	"os"
	"path/filepath"
	"sync"
	"time"

	"github.com/gotd/td/bin"
	"github.com/gotd/td/session"
	"github.com/gotd/td/telegram"
	"github.com/gotd/td/telegram/auth"
	"github.com/gotd/td/telegram/auth/qrlogin"
	"github.com/gotd/td/telegram/dcs"
	"github.com/gotd/td/tg"
	"github.com/gotd/td/tgerr"
	"golang.org/x/net/proxy"
)

// AuthConfig holds user-supplied Telegram API credentials and proxy configuration.
// Note: MediaDownload open-source releases never hardcode developer API credentials.
type AuthConfig struct {
	APIID       int    `json:"api_id"`
	APIHash     string `json:"api_hash"`
	SessionPath string `json:"session_path"`
	ProxyURL    string `json:"proxy_url,omitempty"`
}

// UserInfo summarizes the currently authenticated Telegram account.
type UserInfo struct {
	Authorized bool   `json:"authorized"`
	ID         int64  `json:"id,omitempty"`
	Username   string `json:"username,omitempty"`
	FirstName  string `json:"first_name,omitempty"`
	LastName   string `json:"last_name,omitempty"`
	Phone      string `json:"phone,omitempty"`
	Premium    bool   `json:"premium,omitempty"`
}

// TGManager manages the persistent MTProto client lifecycle, authentication state,
// and active download cancellations.
type TGManager struct {
	mu           sync.Mutex
	emitter      *Emitter
	cfg          AuthConfig
	client       *telegram.Client
	api          *tg.Client
	dispatcher   tg.UpdateDispatcher
	runCancel    context.CancelFunc
	ready        bool
	pendingPhone string
	pendingHash  string
	// Map of task_id -> cancel func for active media downloads
	dlMu      sync.Mutex
	dlCancels map[string]context.CancelFunc
}

func NewTGManager(emitter *Emitter) *TGManager {
	return &TGManager{
		emitter:   emitter,
		dlCancels: make(map[string]context.CancelFunc),
	}
}

// newFloodWaitMiddleware automatically sleeps and retries when Telegram responds with FLOOD_WAIT_X.
func newFloodWaitMiddleware(maxWait time.Duration) telegram.Middleware {
	return telegram.MiddlewareFunc(func(next tg.Invoker) telegram.InvokeFunc {
		return func(ctx context.Context, input bin.Encoder, output bin.Decoder) error {
			for attempt := 0; attempt < 5; attempt++ {
				err := next.Invoke(ctx, input, output)
				if err == nil {
					return nil
				}
				wait, ok := tgerr.AsFloodWait(err)
				if !ok || wait > maxWait {
					return err
				}
				select {
				case <-time.After(wait + 500*time.Millisecond):
				case <-ctx.Done():
					return ctx.Err()
				}
			}
			return next.Invoke(ctx, input, output)
		}
	})
}

func buildResolver(proxyURL string) (dcs.Resolver, error) {
	if proxyURL == "" {
		return nil, nil
	}
	u, err := url.Parse(proxyURL)
	if err != nil {
		return nil, fmt.Errorf("invalid proxy URL: %w", err)
	}
	switch u.Scheme {
	case "socks5", "socks5h":
		var authInfo *proxy.Auth
		if u.User != nil {
			pw, _ := u.User.Password()
			authInfo = &proxy.Auth{
				User:     u.User.Username(),
				Password: pw,
			}
		}
		dialer, err := proxy.SOCKS5("tcp", u.Host, authInfo, proxy.Direct)
		if err != nil {
			return nil, fmt.Errorf("failed to create SOCKS5 dialer: %w", err)
		}
		dcDialer := func(ctx context.Context, network, addr string) (net.Conn, error) {
			if cd, ok := dialer.(proxy.ContextDialer); ok {
				return cd.DialContext(ctx, network, addr)
			}
			return dialer.Dial(network, addr)
		}
		return dcs.Plain(dcs.PlainOptions{Dial: dcDialer}), nil
	case "http", "https":
		// HTTP CONNECT tunnel for MTProto over HTTP proxy
		dialer := func(ctx context.Context, network, addr string) (net.Conn, error) {
			var d net.Dialer
			conn, err := d.DialContext(ctx, "tcp", u.Host)
			if err != nil {
				return nil, err
			}
			req := fmt.Sprintf("CONNECT %s HTTP/1.1\r\nHost: %s\r\n", addr, addr)
			if u.User != nil {
				pw, _ := u.User.Password()
				cred := base64.StdEncoding.EncodeToString([]byte(u.User.Username() + ":" + pw))
				req += fmt.Sprintf("Proxy-Authorization: Basic %s\r\n", cred)
			}
			req += "\r\n"
			if _, err := conn.Write([]byte(req)); err != nil {
				_ = conn.Close()
				return nil, err
			}
			buf := make([]byte, 512)
			n, err := conn.Read(buf)
			if err != nil {
				_ = conn.Close()
				return nil, err
			}
			resp := string(buf[:n])
			if len(resp) < 12 || resp[9:12] != "200" {
				_ = conn.Close()
				return nil, fmt.Errorf("HTTP proxy CONNECT failed: %s", resp)
			}
			return conn, nil
		}
		return dcs.Plain(dcs.PlainOptions{Dial: dialer}), nil
	default:
		return nil, fmt.Errorf("unsupported proxy scheme %q (use socks5:// or http://)", u.Scheme)
	}
}

// Connect initializes and runs the MTProto client in a background goroutine.
func (m *TGManager) Connect(cfg AuthConfig) error {
	if cfg.APIID <= 0 || cfg.APIHash == "" {
		return errors.New("api_id and api_hash are required (obtain them from https://my.telegram.org)")
	}
	if cfg.SessionPath == "" {
		return errors.New("session_path is required")
	}

	m.mu.Lock()
	if m.ready && m.cfg == cfg {
		m.mu.Unlock()
		return nil
	}
	// Stop any previous client instance
	if m.runCancel != nil {
		m.runCancel()
		m.runCancel = nil
		m.ready = false
	}
	m.mu.Unlock()

	if err := os.MkdirAll(filepath.Dir(cfg.SessionPath), 0o700); err != nil {
		return fmt.Errorf("create session dir: %w", err)
	}

	resolver, err := buildResolver(cfg.ProxyURL)
	if err != nil {
		return err
	}

	dispatcher := tg.NewUpdateDispatcher()
	opts := telegram.Options{
		SessionStorage: &session.FileStorage{Path: cfg.SessionPath},
		UpdateHandler:  dispatcher,
		Device: telegram.DeviceConfig{
			DeviceModel:    "MediaDownload Desktop",
			SystemVersion:  "Windows",
			AppVersion:     "1.2.2",
			SystemLangCode: "en",
			LangCode:       "en",
		},
		Middlewares: []telegram.Middleware{
			newFloodWaitMiddleware(60 * time.Second),
		},
	}
	if resolver != nil {
		opts.Resolver = resolver
	}

	client := telegram.NewClient(cfg.APIID, cfg.APIHash, opts)
	ctx, cancel := context.WithCancel(context.Background())
	readyCh := make(chan error, 1)

	go func() {
		err := client.Run(ctx, func(runCtx context.Context) error {
			m.mu.Lock()
			m.cfg = cfg
			m.client = client
			m.api = client.API()
			m.dispatcher = dispatcher
			m.runCancel = cancel
			m.ready = true
			m.mu.Unlock()

			readyCh <- nil
			<-runCtx.Done()
			return runCtx.Err()
		})
		if err != nil && !errors.Is(err, context.Canceled) {
			select {
			case readyCh <- err:
			default:
			}
			m.emitter.EmitEvent("tg_disconnected", map[string]any{"error": err.Error()})
		}
		m.mu.Lock()
		m.ready = false
		m.mu.Unlock()
	}()

	select {
	case err := <-readyCh:
		return err
	case <-time.After(25 * time.Second):
		cancel()
		return errors.New("timed out connecting to Telegram MTProto servers (check proxy settings)")
	}
}

func (m *TGManager) ensureReady() (*telegram.Client, *tg.Client, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if !m.ready || m.client == nil || m.api == nil {
		return nil, nil, errors.New("MTProto client not connected; configure API credentials first")
	}
	return m.client, m.api, nil
}

// AuthStatus checks whether the current session is authorized.
func (m *TGManager) AuthStatus(ctx context.Context) (*UserInfo, error) {
	client, _, err := m.ensureReady()
	if err != nil {
		return &UserInfo{Authorized: false}, nil
	}
	st, err := client.Auth().Status(ctx)
	if err != nil {
		return nil, err
	}
	if !st.Authorized || st.User == nil {
		return &UserInfo{Authorized: false}, nil
	}
	return &UserInfo{
		Authorized: true,
		ID:         st.User.ID,
		Username:   st.User.Username,
		FirstName:  st.User.FirstName,
		LastName:   st.User.LastName,
		Phone:      st.User.Phone,
		Premium:    st.User.Premium,
	}, nil
}

// StartPhoneAuth sends an authentication code to the given phone number.
func (m *TGManager) StartPhoneAuth(ctx context.Context, cfg AuthConfig, phone string) error {
	if err := m.Connect(cfg); err != nil {
		return err
	}
	client, _, err := m.ensureReady()
	if err != nil {
		return err
	}
	sent, err := client.Auth().SendCode(ctx, phone, auth.SendCodeOptions{})
	if err != nil {
		return fmt.Errorf("send code failed: %w", err)
	}
	sCode, ok := sent.(*tg.AuthSentCode)
	if !ok {
		return errors.New("unexpected response from Telegram SendCode")
	}
	m.mu.Lock()
	m.pendingPhone = phone
	m.pendingHash = sCode.PhoneCodeHash
	m.mu.Unlock()
	return nil
}

// VerifyPhoneCode verifies the login code; returns needPassword=true if 2FA is active.
func (m *TGManager) VerifyPhoneCode(ctx context.Context, code string) (*UserInfo, bool, error) {
	client, _, err := m.ensureReady()
	if err != nil {
		return nil, false, err
	}
	m.mu.Lock()
	phone, hash := m.pendingPhone, m.pendingHash
	m.mu.Unlock()
	if phone == "" || hash == "" {
		return nil, false, errors.New("no pending phone login; request a code first")
	}
	_, err = client.Auth().SignIn(ctx, phone, code, hash)
	if errors.Is(err, auth.ErrPasswordAuthNeeded) {
		return nil, true, nil
	}
	if err != nil {
		return nil, false, fmt.Errorf("sign in failed: %w", err)
	}
	info, err := m.AuthStatus(ctx)
	return info, false, err
}

// VerifyPassword completes 2FA SRP password authentication.
func (m *TGManager) VerifyPassword(ctx context.Context, password string) (*UserInfo, error) {
	client, _, err := m.ensureReady()
	if err != nil {
		return nil, err
	}
	if _, err := client.Auth().Password(ctx, password); err != nil {
		return nil, fmt.Errorf("2FA password verification failed: %w", err)
	}
	return m.AuthStatus(ctx)
}

// StartQRAuth initiates Telegram QR login and streams tg://login?token=... events until scanned.
func (m *TGManager) StartQRAuth(ctx context.Context, cfg AuthConfig) error {
	if err := m.Connect(cfg); err != nil {
		return err
	}
	client, _, err := m.ensureReady()
	if err != nil {
		return err
	}
	m.mu.Lock()
	disp := m.dispatcher
	m.mu.Unlock()

	loggedIn := qrlogin.OnLoginToken(disp)
	qrCtx, cancel := context.WithTimeout(ctx, 2*time.Minute)

	go func() {
		defer cancel()
		_, err := client.QR().Auth(qrCtx, loggedIn, func(ctx context.Context, token qrlogin.Token) error {
			m.emitter.EmitEvent("qr_token", map[string]any{
				"url":        token.URL(),
				"expires_at": token.Expires().Unix(),
			})
			return nil
		})
		if err != nil {
			if errors.Is(err, auth.ErrPasswordAuthNeeded) {
				m.emitter.EmitEvent("qr_status", map[string]any{"status": "need_password"})
				return
			}
			m.emitter.EmitEvent("qr_status", map[string]any{"status": "error", "error": err.Error()})
			return
		}
		info, _ := m.AuthStatus(context.Background())
		m.emitter.EmitEvent("qr_status", map[string]any{"status": "authorized", "user": info})
	}()

	return nil
}

// Logout terminates the Telegram session and removes the local session file.
func (m *TGManager) Logout(ctx context.Context) error {
	m.mu.Lock()
	api := m.api
	cancel := m.runCancel
	sessionPath := m.cfg.SessionPath
	m.runCancel = nil
	m.ready = false
	m.mu.Unlock()

	if api != nil {
		_, _ = api.AuthLogOut(ctx)
	}
	if cancel != nil {
		cancel()
	}
	if sessionPath != "" {
		_ = os.Remove(sessionPath)
	}
	return nil
}
