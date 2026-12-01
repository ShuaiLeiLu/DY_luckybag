package main

import "net/http"

func (s *server) startTask(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	if input["mode"] == liveLotteryMode || input["mode"] == liveRedBagMode {
		s.startLiveLotteryTask(w, r, input)
		return
	}
	write(w, response{Code: http.StatusNotImplemented, Message: "当前服务支持启动直播任务"})
}

func (s *server) stopTask(w http.ResponseWriter, r *http.Request) {
	input := body(r)
	if input["mode"] == liveLotteryMode || input["mode"] == liveRedBagMode {
		s.stopLiveLotteryTask(w, r, input)
		return
	}
	write(w, response{Code: http.StatusNotImplemented, Message: "当前服务支持停止直播任务"})
}
