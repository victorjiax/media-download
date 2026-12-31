package main

import (
	"fmt"
	"net/url"
	"regexp"
	"strconv"
	"strings"
)

// ParsedLink represents one parsed Telegram message link or range specification.
type ParsedLink struct {
	Raw        string `json:"raw"`
	IsPrivate  bool   `json:"is_private"`
	Username   string `json:"username,omitempty"`
	ChannelID  int64  `json:"channel_id,omitempty"`
	TopicID    int    `json:"topic_id,omitempty"`
	MessageIDs []int  `json:"message_ids"`
	SingleOnly bool   `json:"single_only"`
}

var rangePattern = regexp.MustCompile(`^(\d+)\s*-\s*(\d+)$`)

// MaxRangeSpan guards against accidental huge link range expansions (e.g. 1-999999).
const MaxRangeSpan = 500

// ParseTelegramLink parses public, private (/c/), web preview (/s/), topic, and ID-range links.
// Examples:
//   - https://t.me/channel_name/1234
//   - https://t.me/s/channel_name/1234
//   - https://t.me/channel_name/100-120
//   - https://t.me/channel_name/55/1234 (topic 55, message 1234)
//   - https://t.me/c/1984220194/512
//   - https://t.me/c/1984220194/10/512 (private topic 10, message 512)
func ParseTelegramLink(raw string) (*ParsedLink, error) {
	trimmed := strings.TrimSpace(raw)
	if trimmed == "" {
		return nil, fmt.Errorf("empty telegram link")
	}
	if !strings.HasPrefix(trimmed, "http://") && !strings.HasPrefix(trimmed, "https://") {
		trimmed = "https://" + trimmed
	}

	u, err := url.Parse(trimmed)
	if err != nil {
		return nil, fmt.Errorf("invalid URL: %w", err)
	}

	host := strings.ToLower(u.Hostname())
	if host != "t.me" && host != "telegram.me" && host != "telegram.dog" && host != "www.t.me" {
		return nil, fmt.Errorf("unsupported telegram host: %s", host)
	}

	segments := make([]string, 0, 4)
	for _, seg := range strings.Split(strings.Trim(u.Path, "/"), "/") {
		if seg != "" {
			segments = append(segments, seg)
		}
	}
	if len(segments) < 2 {
		return nil, fmt.Errorf("link missing message ID: %s", raw)
	}

	res := &ParsedLink{
		Raw:        raw,
		SingleOnly: u.Query().Has("single"),
	}

	// Private channel/supergroup: /c/<channel_id>/<msg_id> or /c/<channel_id>/<topic_id>/<msg_id>
	if segments[0] == "c" {
		if len(segments) < 3 {
			return nil, fmt.Errorf("private link requires channel ID and message ID: %s", raw)
		}
		cid, err := strconv.ParseInt(segments[1], 10, 64)
		if err != nil || cid <= 0 {
			return nil, fmt.Errorf("invalid private channel ID: %s", segments[1])
		}
		res.IsPrivate = true
		res.ChannelID = cid

		var msgSpec string
		if len(segments) >= 4 {
			tid, err := strconv.Atoi(segments[2])
			if err != nil {
				return nil, fmt.Errorf("invalid topic ID: %s", segments[2])
			}
			res.TopicID = tid
			msgSpec = segments[3]
		} else {
			msgSpec = segments[2]
		}

		ids, err := parseMessageIDSpec(msgSpec)
		if err != nil {
			return nil, err
		}
		res.MessageIDs = ids
		return res, nil
	}

	// Web preview prefix: /s/<username>/<msg_id>
	idx := 0
	if segments[0] == "s" {
		idx = 1
	}
	if len(segments)-idx < 2 {
		return nil, fmt.Errorf("public link missing username or message ID: %s", raw)
	}

	res.Username = strings.TrimPrefix(segments[idx], "@")
	if res.Username == "" {
		return nil, fmt.Errorf("empty username in link: %s", raw)
	}

	var msgSpec string
	if len(segments)-idx >= 3 {
		tid, err := strconv.Atoi(segments[idx+1])
		if err != nil {
			return nil, fmt.Errorf("invalid topic ID: %s", segments[idx+1])
		}
		res.TopicID = tid
		msgSpec = segments[idx+2]
	} else {
		msgSpec = segments[idx+1]
	}

	ids, err := parseMessageIDSpec(msgSpec)
	if err != nil {
		return nil, err
	}
	res.MessageIDs = ids
	return res, nil
}

func parseMessageIDSpec(spec string) ([]int, error) {
	spec = strings.TrimSpace(spec)
	if m := rangePattern.FindStringSubmatch(spec); m != nil {
		start, err1 := strconv.Atoi(m[1])
		end, err2 := strconv.Atoi(m[2])
		if err1 != nil || err2 != nil || start <= 0 || end <= 0 {
			return nil, fmt.Errorf("invalid message ID range: %s", spec)
		}
		if end < start {
			start, end = end, start
		}
		if end-start+1 > MaxRangeSpan {
			return nil, fmt.Errorf("message ID range exceeds max span of %d items", MaxRangeSpan)
		}
		ids := make([]int, 0, end-start+1)
		for i := start; i <= end; i++ {
			ids = append(ids, i)
		}
		return ids, nil
	}

	id, err := strconv.Atoi(spec)
	if err != nil || id <= 0 {
		return nil, fmt.Errorf("invalid message ID: %s", spec)
	}
	return []int{id}, nil
}
