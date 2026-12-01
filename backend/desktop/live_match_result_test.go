package main

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"strings"
	"testing"
)

type matchResultTransport func(*http.Request) (*http.Response, error)

func (transport matchResultTransport) RoundTrip(request *http.Request) (*http.Response, error) {
	return transport(request)
}

func matchResultResponse(data string) (*http.Response, error) {
	return &http.Response{
		StatusCode: http.StatusOK,
		Header:     make(http.Header),
		Body:       io.NopCloser(strings.NewReader(fmt.Sprintf(`{"code":200,"data":%s}`, data))),
	}, nil
}

func TestTemplateSyncWakesOnlyImmediatelyUpdatedMatches(t *testing.T) {
	workspace := newWorkspace()
	updated := &workspaceLiveLottery{matchChanged: make(chan struct{})}
	queued := &workspaceLiveLottery{matchChanged: make(chan struct{})}
	other := &workspaceLiveLottery{matchChanged: make(chan struct{})}
	workspace.liveLottery = map[int64]*workspaceLiveLottery{1: updated, 2: queued, 3: other}
	prior := workspace.matchChange(updated)
	workspace.wakeSyncedMatches([]byte(`{"updated":[1],"queued":[2],"skipped":[{"taskId":3}]}`))
	select {
	case <-prior:
	default:
		t.Fatal("updated task stayed in its previous match wait")
	}
	for _, job := range []*workspaceLiveLottery{updated, queued, other} {
		select {
		case <-workspace.matchChange(job):
			t.Fatal("new, deferred, or unrelated match wait was interrupted")
		default:
		}
	}
}

func TestMatchResultErrorClassification(t *testing.T) {
	cases := []struct {
		name, response string
		retry          bool
	}{
		{"live service error", `{"requestId":"3","status":"ERROR","message":"fixture failure"}`, true},
		{"explicit temporary error", `{"requestId":"3","status":"ERROR","retryable":true}`, true},
		{"explicit configuration error", `{"requestId":"3","status":"ERROR","retryable":false}`, false},
		{"old service unsupported template", `{"requestId":"3","status":"ERROR","message":"本机暂不能判定该模板的首轮筛选条件"}`, false},
		{"old service incompatible client", `{"requestId":"3","status":"ERROR","message":"粉丝团福袋自动参与需要新版桌面程序"}`, false},
		{"no candidate", `{"requestId":"3","status":"NO_MATCH"}`, false},
		{"smart no candidate", `{"requestId":"3","status":"NO_MATCH","message":"暂无严格匹配候选，智能进房人数规则待验证"}`, false},
	}
	for _, sample := range cases {
		t.Run(sample.name, func(t *testing.T) {
			workspace := newWorkspace()
			workspace.token = "fixture"
			workspace.client.Transport = matchResultTransport(func(request *http.Request) (*http.Response, error) {
				return matchResultResponse(sample.response)
			})
			assignment, reply := workspace.requestTaskRoom(context.Background(), "fixture", 3, 2, nil, &liveLotteryTaskState{ID: 1})
			if retry := assignment.retryableError(); reply.Code != 200 || retry != sample.retry {
				t.Fatalf("status=%q code=%d retry=%t, want code 200 and retry=%t", assignment.Status, reply.Code, retry, sample.retry)
			}
		})
	}
}

func TestMatchResultRespectsLotteryScope(t *testing.T) {
	for _, sample := range []struct {
		name, scope, roomType, status string
		isPaid                        bool
	}{
		{"free template ignores adjusted paid room", "freeOnly", `"8"`, "NO_MATCH", false},
		{"fans template ignores adjusted free room", "fansClubOnly", "3", "NO_MATCH", false},
		{"fans template accepts numeric string", "fansClubOnly", `"8"`, "ADJUSTED_MATCH", true},
		{"mixed template accepts paid room", "all", "8", "ADJUSTED_MATCH", true},
		{"free template accepts missing type", "freeOnly", "null", "ADJUSTED_MATCH", false},
		{"fans template ignores missing type", "fansClubOnly", "null", "NO_MATCH", false},
		{"older service without a scope", "", "3", "ADJUSTED_MATCH", false},
	} {
		t.Run(sample.name, func(t *testing.T) {
			workspace := newWorkspace()
			workspace.token = "fixture"
			workspace.client.Transport = matchResultTransport(func(request *http.Request) (*http.Response, error) {
				return matchResultResponse(fmt.Sprintf(
					`{"requestId":"3","status":"ADJUSTED_MATCH","lotteryScope":%q,"room":{"roomId":"1000001","webRid":"1000002","lotteryId":"1000003","endTime":1900000000,"type":%s}}`,
					sample.scope, sample.roomType,
				))
			})
			assignment, reply := workspace.requestTaskRoom(context.Background(), "fixture", 3, 2, nil, nil)
			if reply.Code != 200 || assignment.Status != sample.status {
				t.Fatalf("status %q, reply %d, expected %q", assignment.Status, reply.Code, sample.status)
			}
			var wire taskRoomAssignment
			if err := json.Unmarshal(reply.Data, &wire); err != nil || wire.Status != sample.status {
				t.Fatalf("status returned to the workbench differs: %s (%v)", reply.Data, err)
			}
			if sample.status == "NO_MATCH" {
				if assignment.Room != nil || wire.Room != nil || wire.Message == "" {
					t.Fatalf("scope mismatch was still exposed as a candidate: %s", reply.Data)
				}
			} else if room := assignment.Room; room == nil || (room.LotteryType != nil && *room.LotteryType == 8) != sample.isPaid {
				t.Fatalf("unexpected matched lottery type: %+v", room)
			}
		})
	}
}
