package main

import (
	"bytes"
	"context"
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"net/http"
	"net/url"
	"os"
	"strings"
	"testing"
	"time"
)

func TestBoundaryDTOContract(t *testing.T) {
	address := os.Getenv("ZHISUAN_TEST_RUST_API")
	if address == "" {
		t.Skip("requires the disposable Rust API")
	}
	origin, err := url.Parse(address)
	if err != nil || origin.Scheme != "http" || origin.Hostname() != "127.0.0.1" ||
		origin.Port() == "" || origin.Port() == "8788" || origin.User != nil || origin.RequestURI() != "/" {
		t.Fatal("use a disposable API on a separate loopback port")
	}

	ctx, cancel := context.WithTimeout(context.Background(), 20*time.Second)
	defer cancel()
	workspace := newWorkspace()
	upstream := workspace.client.Transport
	workspace.client.Transport = matchResultTransport(func(request *http.Request) (*http.Response, error) {
		local := request.Clone(request.Context())
		local.URL.Host, local.Host = origin.Host, origin.Host
		return upstream.RoundTrip(local)
	})
	call := func(route string, payload any, result any) apiResponse {
		t.Helper()
		body, err := json.Marshal(payload)
		if err != nil {
			t.Fatal(err)
		}
		reply := workspace.request(ctx, http.MethodPost, "/api/"+route, "application/json", bytes.NewReader(body), 5*time.Second)
		if reply.Code != 200 {
			t.Fatalf("%s returned %d: %s", route, reply.Code, reply.Message)
		}
		if result != nil {
			if err := json.Unmarshal(reply.Data, result); err != nil {
				t.Fatalf("%s response could not be read by the desktop: %v", route, err)
			}
		}
		return reply
	}

	var random [6]byte
	if _, err := rand.Read(random[:]); err != nil {
		t.Fatal(err)
	}
	name := "dto" + hex.EncodeToString(random[:])
	account := map[string]string{"userName": name, "password": "fixture-password"}
	call("user/register", account, nil)
	reply := call("user/login", account, nil)
	if len(workspace.sessionToken()) != 43 || workspace.userID <= 0 || strings.Contains(string(reply.Data), "session") {
		t.Fatal("desktop must retain the token and hide it from the page")
	}
	defer call("user/logout", struct{}{}, nil)

	var template struct{ ID int64 }
	call("lottery/taskTemplateSave", json.RawMessage(`{"name":"DTO 验证","payload":{
		"taskType":{"value":"lottery"},"lotteryBagScope":"freeOnly","beforeJoinWait":{"enabled":true},
		"beforeJoinWaitMinSeconds":{"value":2},"beforeJoinWaitMaxSeconds":{"value":4}
	}}`), &template)

	var catalog []struct {
		ID      int64
		Windows []struct {
			ID         int64
			ExternalID string
		}
	}
	call("browser/syncCatalog", map[string]any{"groups": []syncBrowserCatalogGroup{{
		ExternalID: "g", Name: "测试分组",
		Windows: []syncBrowserCatalogWindow{{ExternalID: "w1", Name: "窗口一", Seq: 1}, {ExternalID: "w2", Name: "窗口二", Seq: 2}},
	}}}, &catalog)
	if len(catalog) != 1 || len(catalog[0].Windows) != 2 || catalog[0].Windows[0].ExternalID != "w1" {
		t.Fatalf("unexpected browser catalog: %+v", catalog)
	}
	windowIDs := []int64{catalog[0].Windows[0].ID, catalog[0].Windows[1].ID}
	if template.ID <= 0 || windowIDs[0] <= 0 || windowIDs[1] <= 0 {
		t.Fatal("missing template or window identifier")
	}
	var batch struct {
		BatchID int64
		Tasks   []liveLotteryRunMember
	}
	call("manager/startLiveLotteryBatch", map[string]any{
		"accounts": liveTaskAccountsForTemplate(windowIDs, template.ID), "taskType": "lottery",
	}, &batch)
	if batch.BatchID <= 0 || len(batch.Tasks) != 2 || batch.Tasks[0].TemplateID != template.ID {
		t.Fatalf("unexpected task batch: %+v", batch)
	}
	task := batch.Tasks[0]

	end := time.Now().Unix() + 120
	call("v2/addLiveRoom", map[string]any{"lotteryList": []map[string]any{{
		"lotteryId": "receipt-fixture", "roomId": "internal-room", "webRid": "81001", "endTime": end, "type": 3,
	}}}, nil)
	var needed collectionRoomIDs
	call("v2/checkLiveRoom", collectionRoomIDs{Lottery: []string{"81001", "81002"}, RedBag: []string{"81001"}}, &needed)
	if len(needed.Lottery) != 1 || needed.Lottery[0] != "81002" || len(needed.RedBag) != 1 || needed.RedBag[0] != "81001" {
		t.Fatalf("unexpected collection response: %+v", needed)
	}

	var status liveLotteryTaskState
	call("manager/liveLotteryStatus", map[string]any{"id": task.ID}, &status)
	assignment, assignmentReply := workspace.requestTaskRoom(ctx, workspace.sessionToken(), task.WindowID, template.ID, nil, &status)
	if assignmentReply.Code != 200 || !assignment.matched() || assignment.AssignmentKey == "" || assignment.Room == nil ||
		assignment.Room.LotteryID != "receipt-fixture" || assignment.Room.EndTime != end ||
		assignment.BeforeJoinWait == nil || *assignment.BeforeJoinWait != (activityTimingRange{Minimum: 2, Maximum: 4}) {
		t.Fatalf("desktop could not decode Rust room assignment (%d): %s, %+v", assignmentReply.Code, assignmentReply.Message, assignment)
	}

	var observation liveAccountObservationResult
	call("diagnostics/set", json.RawMessage(`{"value":{"offlineAction":"stop"}}`), nil)
	call("manager/liveAccountObserved", map[string]any{
		"id": task.ID, "status": "offline", "includeStopAction": true, "observedAt": time.Now().UnixMicro(),
	}, &observation)
	if !observation.FirstOffline || observation.StopAction != "stop" {
		t.Fatalf("unexpected offline action: %+v", observation)
	}
	call("manager/stopLiveLotteryBatch", map[string]any{"batchId": batch.BatchID}, nil)

	clock := time.Now().In(time.FixedZone("UTC+8", 8*60*60))
	var plans []struct{ ID int64 }
	call("taskSchedules/save", map[string]any{
		"name": "DTO 计划", "browserGroupIds": []int64{catalog[0].ID}, "templateId": template.ID, "enabled": true,
		"startTime": clock.Add(-3 * time.Minute).Format("15:04"), "endTime": clock.Add(12 * time.Minute).Format("15:04"),
	}, &plans)
	var scheduled []scheduledBrowserTask
	call("taskSchedules/liveDispatch", json.RawMessage(`{"waitForWorkerStart":true,"activeWorkerRuns":[]}`), &scheduled)
	if len(plans) != 1 || len(scheduled) != 2 || scheduled[0].ScheduleRunID <= 0 || scheduled[0].Status != "waiting" ||
		scheduled[0].ProfileID == "" || scheduled[0].ScheduleDeadline == nil || len(scheduled[0].CollectionExternalIDs) != 2 {
		t.Fatalf("unexpected schedule dispatch: %+v", scheduled)
	}
	call("taskSchedules/setEnabled", map[string]any{"id": plans[0].ID, "enabled": false}, nil)
}
