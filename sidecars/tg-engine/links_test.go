package main

import (
	"reflect"
	"testing"
)

func TestParseTelegramLink(t *testing.T) {
	tests := []struct {
		name      string
		input     string
		wantPriv  bool
		wantUser  string
		wantCID   int64
		wantTopic int
		wantIDs   []int
		wantErr   bool
	}{
		{
			name:     "public channel single message",
			input:    "https://t.me/tech_4k_clips/1482",
			wantUser: "tech_4k_clips",
			wantIDs:  []int{1482},
		},
		{
			name:     "public preview prefix",
			input:    "https://t.me/s/tech_4k_clips/99?single",
			wantUser: "tech_4k_clips",
			wantIDs:  []int{99},
		},
		{
			name:     "public channel ID range",
			input:    "https://t.me/design_reels/200-203",
			wantUser: "design_reels",
			wantIDs:  []int{200, 201, 202, 203},
		},
		{
			name:      "public forum topic message",
			input:     "https://t.me/oss_forum/12/889",
			wantUser:  "oss_forum",
			wantTopic: 12,
			wantIDs:   []int{889},
		},
		{
			name:     "private channel single message",
			input:    "https://t.me/c/1984220194/512",
			wantPriv: true,
			wantCID:  1984220194,
			wantIDs:  []int{512},
		},
		{
			name:      "private forum topic range",
			input:     "https://t.me/c/1984220194/7/10-12",
			wantPriv:  true,
			wantCID:   1984220194,
			wantTopic: 7,
			wantIDs:   []int{10, 11, 12},
		},
		{
			name:    "unsupported host",
			input:   "https://example.com/foo/123",
			wantErr: true,
		},
		{
			name:    "range too large",
			input:   "https://t.me/foo/1-9999",
			wantErr: true,
		},
	}

	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			got, err := ParseTelegramLink(tc.input)
			if tc.wantErr {
				if err == nil {
					t.Fatalf("expected error for %q, got nil", tc.input)
				}
				return
			}
			if err != nil {
				t.Fatalf("unexpected error for %q: %v", tc.input, err)
			}
			if got.IsPrivate != tc.wantPriv || got.Username != tc.wantUser || got.ChannelID != tc.wantCID || got.TopicID != tc.wantTopic {
				t.Fatalf("metadata mismatch: got %+v", got)
			}
			if !reflect.DeepEqual(got.MessageIDs, tc.wantIDs) {
				t.Fatalf("IDs mismatch: got %v, want %v", got.MessageIDs, tc.wantIDs)
			}
		})
	}
}

func TestResumeStatePersistence(t *testing.T) {
	p := t.TempDir() + "/video.mp4.mvresume"
	st := loadResumeState(p, 5*tgChunkSize)
	st.Done[0] = true
	st.Done[2] = true
	saveResumeState(p, st)

	loaded := loadResumeState(p, 5*tgChunkSize)
	if !loaded.Done[0] || loaded.Done[1] || !loaded.Done[2] {
		t.Fatalf("unexpected resume bitmap: %+v", loaded.Done)
	}

	// Mismatched total size resets state cleanly
	reset := loadResumeState(p, 9*tgChunkSize)
	if len(reset.Done) != 0 {
		t.Fatalf("expected clean reset on size mismatch, got %+v", reset.Done)
	}
}

func TestExpandStrippedJPEG(t *testing.T) {
	stripped := []byte{0x01, 0x28, 0x1e, 0xaa, 0xbb, 0xcc}
	jpeg := expandStrippedJPEG(stripped)
	if len(jpeg) != len(tgStrippedJPEGHeader)+5 {
		t.Fatalf("unexpected jpeg len %d", len(jpeg))
	}
	if jpeg[0] != 0xff || jpeg[1] != 0xd8 {
		t.Fatalf("missing JPEG SOI header")
	}
	if jpeg[164] != 0x28 || jpeg[166] != 0x1e {
		t.Fatalf("dimensions not written: h=%x w=%x", jpeg[164], jpeg[166])
	}
	if jpeg[len(jpeg)-2] != 0xff || jpeg[len(jpeg)-1] != 0xd9 {
		t.Fatalf("missing JPEG EOI footer")
	}
	if expandStrippedJPEG([]byte{0x02, 0x10, 0x10}) != nil {
		t.Fatalf("expected nil for unsupported stripped version")
	}
}


