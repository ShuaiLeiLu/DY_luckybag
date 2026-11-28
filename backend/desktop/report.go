package main

import (
	"bytes"
	"context"
	"encoding/csv"
	"encoding/json"
	"errors"
	"fmt"
	"math/big"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"time"
	"unicode"

	"github.com/egoist/mygo"
)

type dailyReportFilter struct {
	Group           string `json:"group"`
	From            string `json:"from"`
	Through         string `json:"through"`
	WindowName      string `json:"windowName,omitempty"`
	AccountCode     string `json:"accountCode,omitempty"`
	AccountNickName string `json:"accountNickName,omitempty"`
}

type dailyReport struct {
	Total      int64 `json:"total"`
	Statistics []struct {
		Field string `json:"field"`
		Total string `json:"total"`
		Count int64  `json:"count"`
	} `json:"statistics"`
}

var reportLabels = map[string]string{
	"lottery_participant_count": "福袋参与次数", "lottery_win_count": "福袋中奖次数",
	"lottery_spend_diamond_count": "福袋消耗钻石", "lottery_win_diamond_count": "福袋获得钻石",
	"red_bag_participant_count": "红包参与次数", "red_bag_win_count": "红包中奖次数",
	"red_bag_spend_diamond_count": "红包消耗钻石", "red_bag_win_diamond_count": "红包钻石及礼物折算",
	"physical_count": "实物数量",
}

func reportText(value string) string {
	trimmed := strings.TrimLeftFunc(value, func(character rune) bool {
		return unicode.IsSpace(character) || unicode.IsControl(character) || character == '\uFEFF'
	})
	if trimmed != "" && strings.ContainsRune("=+-@＝＋－＠", []rune(trimmed)[0]) {
		return "'" + value
	}
	return value
}

func dailyCSV(filter dailyReportFilter, report dailyReport) ([]byte, error) {
	var output bytes.Buffer
	output.WriteString("\uFEFF")
	writer := csv.NewWriter(&output)
	writer.UseCRLF = true
	header := []string{"分组（空白表示全部）", "开始日期（北京时间）", "结束日期（北京时间，含当天）", "筛选命中条数", "指标", "汇总值", "有记录条数"}
	var detailValues []string
	for _, field := range []struct{ label, value string }{
		{"窗口名称", filter.WindowName}, {"账号编号", filter.AccountCode}, {"账号昵称", filter.AccountNickName},
	} {
		if value := strings.TrimSpace(field.value); value != "" {
			header = append(header, field.label)
			detailValues = append(detailValues, reportText(value))
		}
	}
	rows := [][]string{header}
	for _, metric := range report.Statistics {
		label, known := reportLabels[metric.Field]
		if !known {
			continue
		}
		value := "未记录"
		if metric.Count < 0 || metric.Count > report.Total {
			return nil, errors.New("invalid metric count")
		}
		if metric.Count > 0 {
			amount, valid := new(big.Int).SetString(metric.Total, 10)
			if !valid || amount.Sign() < 0 {
				return nil, errors.New("invalid metric total")
			}
			value = amount.String()
		}
		row := []string{reportText(filter.Group), filter.From, filter.Through, fmt.Sprint(report.Total), label, value, fmt.Sprint(metric.Count)}
		rows = append(rows, append(row, detailValues...))
	}
	if len(rows) == 1 {
		return nil, errors.New("no recognized metrics")
	}
	if err := writer.WriteAll(rows); err != nil {
		return nil, err
	}
	return output.Bytes(), nil
}

func (workspace *Workspace) ExportDaily(ctx context.Context, filter dailyReportFilter) apiResponse {
	if !workspace.trustedCaller(ctx) {
		return apiResponse{Code: 403, Message: "不支持的本地请求"}
	}
	workspace.mu.Lock()
	token := workspace.token
	workspace.mu.Unlock()
	if token == "" {
		return apiResponse{Code: 401, Message: "请先登录本地账号"}
	}
	filter.Group = strings.TrimSpace(filter.Group)
	payload, _ := json.Marshal(struct {
		dailyReportFilter
		Kind string `json:"kind"`
	}{dailyReportFilter: filter, Kind: "daily"})
	result := workspace.request(ctx, http.MethodPost, workspaceRoutes["listHistory"], "application/json", bytes.NewReader(payload), 5*time.Second)
	if result.Code != 200 {
		return result
	}
	var report dailyReport
	if err := json.Unmarshal(result.Data, &report); err != nil {
		return apiResponse{Code: 502, Message: "日报数据格式不正确"}
	}
	if report.Total == 0 {
		return apiResponse{Code: 404, Message: "当前筛选没有可导出的日报"}
	}
	for _, date := range []string{filter.From, filter.Through} {
		if date != "" {
			if _, err := time.Parse(time.DateOnly, date); err != nil {
				return apiResponse{Code: 400, Message: "筛选日期无效"}
			}
		}
	}
	data, err := dailyCSV(filter, report)
	if err != nil {
		return apiResponse{Code: 502, Message: "日报指标格式不正确"}
	}
	name, err := mygo.Dialog.Save(mygo.SaveDialogOptions{
		Parent: mygo.CallerWindow(ctx), Title: "保存日报汇总", DefaultPath: "日报汇总.csv",
		Filters: []mygo.FileFilter{{Name: "CSV 文件", Extensions: []string{"csv"}}},
	})
	if err != nil {
		return apiResponse{Code: 500, Message: "无法打开保存对话框"}
	}
	if name == "" {
		return apiResponse{Code: 200, Data: json.RawMessage(`{"cancelled":true}`)}
	}
	if !strings.EqualFold(filepath.Ext(name), ".csv") {
		name += ".csv"
	}
	workspace.mu.Lock()
	defer workspace.mu.Unlock()
	if ctx.Err() != nil || workspace.token != token {
		return apiResponse{Code: 409, Message: "本地会话已变更，请重新查询后导出"}
	}
	file, err := os.OpenFile(name, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
	if errors.Is(err, os.ErrExist) {
		return apiResponse{Code: 409, Message: "已有同名文件，请换一个文件名"}
	}
	if err != nil {
		return apiResponse{Code: 500, Message: "无法创建日报文件"}
	}
	_, writeErr := file.Write(data)
	closeErr := file.Close()
	if errors.Join(writeErr, closeErr) != nil {
		return apiResponse{Code: 500, Message: "日报文件未完整写入，请检查磁盘后重试"}
	}
	return apiResponse{Code: 200, Data: json.RawMessage(`{"cancelled":false}`)}
}
