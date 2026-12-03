use super::*;
use crate::task_sounds::{self, Sound};
use tokio::sync::{MutexGuard, oneshot};

#[cfg(test)]
mod tests;

#[derive(Debug)]
pub(super) enum Outcome {
    Unobserved(&'static str),
    Rematch,
    Recorded { waiting: bool, skip: bool },
    CloseRound { waiting: bool, after_wait: bool },
    Stopped,
    KeepWindow,
    CloseWindow,
}

pub(super) enum Observed {
    Finished(Outcome),
    Draw(&'static str, Value),
    Exception(&'static str, &'static str),
    Unconfirmed(Stage, &'static str),
}

pub(super) struct JoinReceipt<'a> {
    pub(super) _guard: MutexGuard<'a, ()>,
    pub(super) fields: Value,
    pub(super) deadline: Option<i64>,
}

const JOIN_GRACE_MS: i64 = 5000;
const DRAW_GRACE_MS: i64 = 20_000;

pub(super) const VERIFICATION_MESSAGE: &str = "直播间出现滑块验证，请检查账号窗口。";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    Waiting,
    Prepared,
    Joined,
}

impl Stage {
    pub(super) fn grace(self) -> i64 {
        match self {
            Self::Waiting => 0,
            Self::Prepared => JOIN_GRACE_MS,
            Self::Joined => DRAW_GRACE_MS,
        }
    }
}

pub(super) struct Round<'a> {
    pub(super) workspace: &'a Arc<Workspace>,
    pub(super) work: &'a Work,
    pub(super) state: &'a Status,
    pub(super) room: &'a Room,
    pub(super) assignment: &'a Assignment,
    pub(super) started_ms: i64,
    pub(super) page: &'a TaskPage,
    pub(super) join: Option<oneshot::Sender<JoinReceipt<'a>>>,
}

impl Round<'_> {
    pub(super) async fn send_join(&mut self, fields: Value, deadline: Option<i64>) {
        let receipt = JoinReceipt {
            _guard: self.work.join_receipt.lock().await,
            fields,
            deadline,
        };
        let _ = self
            .join
            .take()
            .expect("participation is reported once per room")
            .send(receipt);
    }

    pub(super) async fn finish(
        &self,
        cancelled: &mut watch::Receiver<bool>,
        observed: Observed,
        saved: Option<bool>,
    ) -> Outcome {
        if !current(self.workspace, self.work, cancelled)
            || matches!(observed, Observed::Finished(Outcome::Stopped))
        {
            return Outcome::Stopped;
        }
        if saved == Some(false) && !matches!(observed, Observed::Exception("verification", _)) {
            return self
                .unconfirmed(cancelled, Stage::Joined, "本机未能保存参与确认")
                .await;
        }
        match observed {
            Observed::Finished(outcome) => outcome,
            Observed::Draw(status, fields) => self.settle(cancelled, (status, fields)).await,
            Observed::Exception(status, message) => {
                self.exception(cancelled, status, message).await
            }
            Observed::Unconfirmed(stage, reason) => {
                self.unconfirmed(cancelled, stage, reason).await
            }
        }
    }

    pub(super) async fn prepare(
        &self,
        cancelled: &mut watch::Receiver<bool>,
        fields: Value,
    ) -> Result<Reply, Outcome> {
        let reply = update(
            self.workspace,
            self.work,
            cancelled,
            self.state,
            "prepared",
            fields,
        )
        .await;
        if reply.code == 200 {
            return if reply.data["id"].as_i64() == Some(self.work.member.id)
                && reply.data["status"] == "prepared"
            {
                Ok(reply)
            } else {
                Err(Outcome::Stopped)
            };
        }
        if reply.code == 409 {
            let data = reply.data;
            let rematch = data["templateChanged"] == true
                || data["id"].as_i64() == Some(self.work.member.id)
                    && Progress::deserialize(&data["progress"]).is_ok_and(|progress| {
                        let resting = progress.resume_at.is_some();
                        let fill = progress.fill;
                        let phase_changed =
                            (resting && fill.is_some()) != (self.state.scope().0 == "rest");
                        let revision = self
                            .state
                            .progress
                            .as_ref()
                            .map_or(0, |progress| progress.template_revision);
                        phase_changed
                            || progress.template_revision != revision
                            || resting && fill.is_none_or(|fill| fill.blocked_at.is_some())
                    });
            return Err(if rematch {
                Outcome::Rematch
            } else {
                Outcome::Unobserved("活动登记已失效")
            });
        }
        let _ = update(
            self.workspace,
            self.work,
            cancelled,
            self.state,
            "failed",
            json!({"message":"本机未能登记待参与活动"}),
        )
        .await;
        Err(Outcome::Stopped)
    }

    pub(super) fn temporary_deadline(&self, preparation: &Reply) -> Option<i64> {
        if self.state.scope().0 == "rest" && !self.assignment.assignment_key.is_empty() {
            return None;
        }
        let progress = &preparation.data["progress"];
        if !progress["fill"].is_object() {
            return None;
        }
        clock_millis(progress["resumeAt"].as_str()?)
    }

    async fn exception(
        &self,
        cancelled: &mut watch::Receiver<bool>,
        status: &str,
        message: &str,
    ) -> Outcome {
        let mut fields = self.identity();
        fields["message"] = json!(message);
        let reply = update(
            self.workspace,
            self.work,
            cancelled,
            self.state,
            status,
            fields,
        )
        .await;
        if reply.code == 409 {
            return Outcome::Rematch;
        }
        if reply.code != 200 || reply.data["id"].as_i64() != Some(self.work.member.id) {
            return Outcome::Stopped;
        }
        let tag = match status {
            "verification" => "captcha",
            "insufficientBalance" => "insufficientBalance",
            _ => "missingLottery",
        };
        self.page
            .tag_exception(self.workspace, self.work.key.0, tag);
        match reply.data["status"].as_str() {
            Some("waiting") => Outcome::Recorded {
                waiting: true,
                skip: true,
            },
            Some("failed") => {
                self.notify(Sound::Error);
                if reply.data["closeBrowser"] == true {
                    Outcome::CloseWindow
                } else {
                    Outcome::KeepWindow
                }
            }
            _ => Outcome::Stopped,
        }
    }

    pub(super) fn identity(&self) -> Value {
        json!({
            "activityId":self.room.activity_id(),"webRid":self.room.web_rid,
            "roomId":self.room.room_id,"endTime":self.room.end_time
        })
    }

    async fn settle(
        &self,
        cancelled: &mut watch::Receiver<bool>,
        (status, fields): (&str, Value),
    ) -> Outcome {
        let reply = update(
            self.workspace,
            self.work,
            cancelled,
            self.state,
            status,
            fields,
        )
        .await;
        if reply.code == 200 && reply.data["id"].as_i64() == Some(self.work.member.id) {
            let progress = &reply.data["progress"];
            let confirmed = if progress.is_object() {
                &progress["lastResult"]
            } else {
                &reply.data["status"]
            };
            if matches!(status, "won" | "lost") && confirmed == status {
                if status == "won" {
                    self.notify(Sound::Win);
                }
                let after_wait = progress["afterDrawUntil"].is_string();
                if self.assignment.close_browser_after_bag_open
                    && (after_wait || reply.data["status"] != "completed")
                {
                    return Outcome::CloseRound {
                        waiting: reply.data["status"] == "waiting",
                        after_wait,
                    };
                }
            }
        }
        self.recorded(reply, false)
    }

    fn notify(&self, sound: Sound) {
        let workspace = Arc::clone(self.workspace);
        let generation = self.work.key.0;
        tokio::spawn(async move { task_sounds::notify(&workspace, generation, sound).await });
    }

    async fn unconfirmed(
        &self,
        cancelled: &mut watch::Receiver<bool>,
        stage: Stage,
        reason: &'static str,
    ) -> Outcome {
        if stage == Stage::Waiting {
            return Outcome::Unobserved(reason);
        }
        let mut fields = self.identity();
        fields["retryReceipt"] = json!(true);
        fields["receiptSource"] = json!("dom");
        fields["message"] = json!(if stage == Stage::Joined && reason == "活动结束" {
            "未收到可核对的开奖结果"
        } else if stage == Stage::Prepared && reason == "活动结束" {
            "未收到参与确认"
        } else {
            reason
        });
        let reply = update(
            self.workspace,
            self.work,
            cancelled,
            self.state,
            "unconfirmed",
            fields,
        )
        .await;
        self.recorded(reply, true)
    }

    fn recorded(&self, reply: Reply, skip: bool) -> Outcome {
        if reply.code == 200 && reply.data["id"].as_i64() == Some(self.work.member.id) {
            Outcome::Recorded {
                waiting: reply.data["status"] == "waiting",
                skip,
            }
        } else {
            Outcome::Stopped
        }
    }
}
