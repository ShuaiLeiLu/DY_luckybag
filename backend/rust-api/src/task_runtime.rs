use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow, types::Json};

use crate::bag_round::{Plan, Round, Slot};
use crate::browser::positive_id;
use crate::reply::ApiError;
use crate::task_progress::{
    Availability, Progress, format_time, progress_has_offsets, progress_value, read_progress,
};
use crate::{Fields, room_criteria, task_creation::Template};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snapshot {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) id: i64,
    pub(crate) name: String,
    pub(crate) config: Value,
}
fn is_zero(value: &i64) -> bool {
    *value == 0
}
fn is_false(value: &bool) -> bool {
    !*value
}

impl From<Template> for Snapshot {
    fn from(value: Template) -> Self {
        Self {
            id: value.id,
            name: value.name,
            config: value.config,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Change {
    pub(crate) template: Snapshot,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) future_rest: Option<Snapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) rest_cycle: Option<i64>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) before_assignment: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Assignment {
    pub(crate) key: String,
    pub(crate) activity_id: String,
    pub(crate) web_rid: String,
    pub(crate) room_id: String,
    pub(crate) end_time: i64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) accepted: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) settled: bool,
}

pub(crate) struct Task {
    pub(crate) id: i64,
    pub(crate) window: i64,
    pub(crate) template: i64,
    pub(crate) status: String,
    pub(crate) activity: Option<String>,
    pub(crate) web: Option<String>,
    pub(crate) room: Option<String>,
    pub(crate) end: Option<i64>,
    pub(crate) joined: Option<DateTime<Utc>>,
    pub(crate) message: String,
    pub(crate) progress: Option<Progress>,
    stored_progress: Option<Value>,
    pub(crate) batch: Option<i64>,
    pub(crate) kind: String,
    pub(crate) deadline: Option<DateTime<Utc>>,
    pub(crate) activity_kind: Option<String>,
    pub(crate) offline_action: String,
    pub(crate) config: Option<Value>,
    pub(crate) rest: Option<Snapshot>,
    pub(crate) active_rest: Option<Snapshot>,
    pub(crate) pending: Vec<Change>,
    pub(crate) assignment: Option<Assignment>,
    pub(crate) close_browser: bool,
    pub(crate) retry_seconds: i64,
}

impl<'r> sqlx::FromRow<'r, PgRow> for Task {
    fn from_row(row: &'r PgRow) -> Result<Self, sqlx::Error> {
        let mut stored_progress = row
            .try_get::<Option<Value>, _>("progress")?
            .unwrap_or_default();
        let progress = read_progress(&mut stored_progress)?;
        Ok(Self {
            id: row.try_get("id")?,
            window: row.try_get("window_id")?,
            template: row.try_get("template_id")?,
            status: row.try_get("status")?,
            activity: row.try_get("activity_id")?,
            web: row.try_get("web_rid")?,
            room: row.try_get("room_id")?,
            end: row.try_get("end_time")?,
            joined: row.try_get("joined_at")?,
            message: row.try_get("message")?,
            progress,
            stored_progress: progress_has_offsets(&stored_progress).then_some(stored_progress),
            batch: row.try_get("batch_id")?,
            kind: row.try_get("task_type")?,
            deadline: row.try_get("schedule_deadline")?,
            activity_kind: row.try_get("active_activity_kind")?,
            offline_action: row.try_get("account_offline_stop_action")?,
            config: row.try_get("config")?,
            rest: row
                .try_get::<Option<Json<Option<_>>>, _>("rest_template")?
                .and_then(|j| j.0),
            active_rest: row
                .try_get::<Option<Json<Option<_>>>, _>("active_rest_template")?
                .and_then(|j| j.0),
            pending: row
                .try_get::<Option<Json<Option<_>>>, _>("pending_template_sync")?
                .and_then(|j| j.0)
                .unwrap_or_default(),
            assignment: row
                .try_get::<Option<Json<Option<_>>>, _>("match_assignment")?
                .and_then(|j| j.0),
            close_browser: false,
            retry_seconds: 0,
        })
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum ProgressPayload<'a> {
    Current(&'a Progress),
    WithStoredOffsets(Value),
}

pub(crate) async fn lock(
    db: &mut PgConnection,
    owner: i64,
    id: i64,
) -> Result<Option<Task>, sqlx::Error> {
    sqlx::query_as(
        "select id,window_id,template_id,status,activity_id,web_rid,room_id,end_time,joined_at,message,progress,batch_id,
         task_type,schedule_deadline,active_activity_kind,account_offline_stop_action,config,rest_template,active_rest_template,
         pending_template_sync,match_assignment from live_lottery_tasks where user_id=$1 and id=$2 for update"
    ).bind(owner).bind(id).fetch_optional(db).await
}

impl Task {
    fn progress_payload(&self) -> Option<ProgressPayload<'_>> {
        self.progress.as_ref().map(|progress| {
            self.stored_progress
                .as_ref()
                .map_or(ProgressPayload::Current(progress), |stored| {
                    ProgressPayload::WithStoredOffsets(progress_value(progress, stored))
                })
        })
    }

    pub(crate) async fn save(
        &mut self,
        db: &mut PgConnection,
        owner: i64,
        now: DateTime<Utc>,
    ) -> Result<(), sqlx::Error> {
        if !self.is_active() {
            self.assignment = None;
        }
        sqlx::query(
            "update live_lottery_tasks set status=$3,activity_id=$4,web_rid=$5,room_id=$6,end_time=$7,joined_at=$8,
             message=$9,progress=$10,updated_at=$11,active_activity_kind=$12,template_id=$13,config=$14,rest_template=$15,
             active_rest_template=$16,pending_template_sync=$17,task_type=$18,match_assignment=$19 where user_id=$1 and id=$2"
        ).bind(owner).bind(self.id).bind(&self.status).bind(&self.activity).bind(&self.web).bind(&self.room).bind(self.end)
         .bind(self.joined).bind(&self.message).bind(self.progress_payload().map(Json)).bind(now).bind(&self.activity_kind)
         .bind(self.template).bind(&self.config).bind(self.rest.as_ref().map(Json)).bind(self.active_rest.as_ref().map(Json))
         .bind((!self.pending.is_empty()).then_some(Json(&self.pending))).bind(&self.kind)
         .bind(self.assignment.as_ref().map(Json)).execute(db).await?;
        Ok(())
    }

    pub(crate) fn json(&self) -> Value {
        let mut task = json!({"id":self.id,"windowId":self.window,"templateId":self.template,"status":self.status,
            "joined":self.joined.is_some(),"taskType":self.kind,"lotteryParticipationCount":0,"winningCount":0,
            "totalDiamonds":0,"spendDiamond":0,"redBagParticipationCount":0,"redBagWinningCount":0,
            "redBagTotalDiamonds":0,"redBagSpendDiamond":0});
        for (field, value) in [
            ("activityId", json!(self.activity)),
            ("webRid", json!(self.web)),
            ("endTime", json!(self.end)),
            ("progress", json!(self.progress_payload())),
            ("batchId", json!(self.batch)),
            (
                "scheduleDeadline",
                json!(self.deadline.as_ref().map(format_time)),
            ),
        ] {
            if !value.is_null() {
                task[field] = value;
            }
        }
        for (field, value) in [
            ("message", &self.message),
            ("offlineStopAction", &self.offline_action),
        ] {
            if !value.is_empty() {
                task[field] = json!(value);
            }
        }
        if self.close_browser {
            task["closeBrowser"] = json!(true);
        }
        if self.retry_seconds != 0 {
            task["browserRetrySeconds"] = json!(self.retry_seconds);
        }
        if let Some(kind) = self
            .rest
            .as_ref()
            .and_then(|rest| rest.config["taskType"]["value"].as_str())
            .filter(|kind| !kind.is_empty())
        {
            task["restTaskType"] = json!(kind);
        }
        task
    }

    pub(crate) fn is_active(&self) -> bool {
        matches!(self.status.as_str(), "waiting" | "prepared" | "joined")
    }
    pub(crate) fn validate_config(&self) -> Result<(), ApiError> {
        if self.progress.is_some() && !self.config.as_ref().is_some_and(Value::is_object) {
            return Err(ApiError::unavailable());
        }
        Ok(())
    }
    pub(crate) fn ended_at(&self, now: DateTime<Utc>) -> bool {
        self.deadline.is_some_and(|end| end <= now)
    }
    pub(crate) fn filling(&self) -> bool {
        self.progress
            .as_ref()
            .is_some_and(|p| p.fill.is_some() && p.resume_at.is_some())
    }
    pub(crate) fn after_draw(&self, now: DateTime<Utc>) -> bool {
        self.progress
            .as_ref()
            .and_then(|p| p.after_draw_until)
            .is_some_and(|until| until > now)
    }
    pub(crate) fn finishes_assigned_rest(&self) -> bool {
        self.filling() && self.assignment.as_ref().is_some_and(|a| a.accepted)
    }
    pub(crate) fn effective_kind(&self) -> &str {
        if self.filling() {
            &self
                .progress
                .as_ref()
                .unwrap()
                .fill
                .as_ref()
                .unwrap()
                .task_type
        } else {
            &self.kind
        }
    }
    pub(crate) fn receipt_kind(&self) -> &str {
        self.activity_kind.as_deref().unwrap_or(&self.kind)
    }
    pub(crate) fn effective_config(&self) -> &Value {
        if self.filling()
            && let Some(rest) = self.active_rest.as_ref().or(self.rest.as_ref())
        {
            return &rest.config;
        }
        self.config.as_ref().unwrap_or(&Value::Null)
    }
    pub(crate) fn response_config(&self) -> Result<&Value, ApiError> {
        let config = self
            .pending_for_activity()
            .filter(|change| !change.before_assignment)
            .map_or_else(|| self.effective_config(), |change| &change.template.config);
        config
            .is_object()
            .then_some(config)
            .ok_or_else(ApiError::unavailable)
    }
    pub(crate) fn pending_for_activity(&self) -> Option<&Change> {
        let cycle = self
            .progress
            .as_ref()
            .filter(|_| self.filling())
            .map(|p| p.rounds);
        self.pending
            .iter()
            .rev()
            .find(|change| change.rest_cycle == cycle)
    }
    pub(crate) fn phase_matches(&self, input: &Fields) -> bool {
        let phase = input
            .get("phase")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let kind = input
            .get("taskType")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if self.filling() {
            phase == "rest" && kind == self.effective_kind()
        } else {
            matches!(phase, "" | "main") && (kind.is_empty() || kind == self.kind)
        }
    }
    pub(crate) fn revision_matches(&self, input: &Fields) -> bool {
        let revision = self.progress.as_ref().map_or(0, |p| p.template_revision);
        if revision == 0 {
            input.get("templateRevision").is_none_or(Value::is_null)
        } else {
            input.get("templateRevision").and_then(positive_id) == Some(revision)
        }
    }
    pub(crate) fn receipt_matches(&self, input: &Fields) -> bool {
        self.activity.as_deref().is_some_and(|activity| {
            input.get("activityId").and_then(Value::as_str) == Some(activity)
        }) && self
            .room
            .as_deref()
            .is_some_and(|room| input.get("roomId").and_then(Value::as_str) == Some(room))
            && self
                .web
                .as_deref()
                .is_some_and(|web| input.get("webRid").and_then(Value::as_str) == Some(web))
            && self.end.is_some()
            && input.get("endTime").and_then(positive_id) == self.end
    }
    pub(crate) fn release(&mut self) {
        self.status = "waiting".into();
        self.joined = None;
        self.clear_activity();
    }
    pub(crate) fn clear_activity(&mut self) {
        self.activity = None;
        self.web = None;
        self.room = None;
        self.end = None;
        self.activity_kind = None;
    }
    pub(crate) fn finish_rest(&mut self, now: DateTime<Utc>) {
        if let Some(progress) = self.progress.as_mut() {
            progress.finish_rest(
                &self.kind,
                self.deadline.map_or(now, |deadline| deadline.min(now)),
            );
        }
    }

    fn apply_pending(&mut self, now: DateTime<Utc>) -> Result<(), ApiError> {
        for change in std::mem::take(&mut self.pending) {
            let filling = self.filling();
            let Some(progress) = self.progress.as_mut() else {
                return Ok(());
            };
            if !change.template.config.is_object() {
                return Err(ApiError::unavailable());
            }
            if let Some(cycle) = change.rest_cycle
                && (!filling
                    || progress.rounds != cycle
                    || progress.resume_at.is_none_or(|time| now >= time))
            {
                continue;
            }
            let kind =
                room_criteria::kind(&change.template.config).ok_or_else(ApiError::unavailable)?;
            if change.rest_cycle.is_some() {
                let fill = progress.fill.as_mut().unwrap();
                if fill.task_type == "lottery"
                    && fill.bag_round.is_none()
                    && let Some(snapshot) = self.active_rest.as_ref().or(self.rest.as_ref())
                {
                    preserve_round(&snapshot.config, &mut fill.bag_round);
                }
                progress.switch_fill(&self.kind, kind, &change.template.name, now);
                if self
                    .rest
                    .as_ref()
                    .is_some_and(|rest| rest.id == change.template.id)
                {
                    self.rest = Some(change.template.clone());
                }
                self.active_rest = Some(change.template);
            } else {
                let previous = self.config.as_ref().unwrap_or(&Value::Null);
                preserve_round(previous, &mut progress.bag_round);
                if filling && self.active_rest.is_none() {
                    self.active_rest = self.rest.clone();
                }
                if self.kind != kind {
                    progress.switch_main(&self.kind, now);
                    self.kind = kind.into();
                }
                progress.reschedule_rest(previous, &change.template.config, now);
                self.template = change.template.id;
                self.config = Some(change.template.config);
                self.rest = change.future_rest;
            }
            progress.template_revision += 1;
            progress.join_limit_after_next = false;
            progress.match_message.clear();
            self.message.clear();
        }
        Ok(())
    }

    pub(crate) fn advance(&mut self, now: DateTime<Utc>) -> Result<bool, ApiError> {
        if self.progress.is_none() {
            return Ok(true);
        }
        if self.after_draw(now) {
            return Ok(false);
        }
        self.progress.as_mut().unwrap().after_draw_until = None;
        let mut defer_count = false;
        if self
            .assignment
            .as_ref()
            .is_some_and(|assignment| assignment.settled)
        {
            self.assignment = None;
            if self
                .pending_for_activity()
                .is_some_and(|change| change.before_assignment)
            {
                defer_count = !self.filling() && self.advance_current(now);
                if self.status == "completed" {
                    self.pending.clear();
                    return Ok(false);
                }
            }
        }
        let previous = self.kind.clone();
        self.apply_pending(now)?;
        if defer_count && self.kind == previous {
            self.progress.as_mut().unwrap().join_limit_after_next = true;
        }
        Ok(self.advance_current(now))
    }

    pub(crate) fn advance_current(&mut self, now: DateTime<Utc>) -> bool {
        let Some(progress) = self.progress.as_mut() else {
            return true;
        };
        if progress.fill.is_some()
            && let Some(resume) = progress.resume_at.filter(|deadline| *deadline <= now)
        {
            progress.close_fill(&self.kind, resume);
            self.active_rest = None;
            self.message.clear();
        }
        if progress.resume_at.is_some_and(|resume| resume > now) {
            if progress.fill.is_none() {
                return false;
            }
            return advance_fill(
                progress,
                self.active_rest.as_ref().or(self.rest.as_ref()),
                now,
            );
        }
        let config = self.config.as_ref().unwrap_or(&Value::Null);
        match progress.advance(config, &self.kind, now) {
            Availability::Ready => true,
            Availability::Completed => {
                self.status = "completed".into();
                false
            }
            Availability::Resting
                if progress.resume_at.is_some() && progress.has_configured_rest(config) =>
            {
                advance_fill(progress, self.rest.as_ref(), now)
            }
            Availability::Resting => false,
        }
    }

    pub(crate) fn advance_current_fill(&mut self, now: DateTime<Utc>) -> bool {
        self.progress.as_mut().is_some_and(|progress| {
            advance_fill(
                progress,
                self.active_rest.as_ref().or(self.rest.as_ref()),
                now,
            )
        })
    }

    pub(crate) fn scope(&self) -> Option<&'static str> {
        let progress = self.progress.as_ref()?;
        let config = self.effective_config();
        (room_criteria::kind(config) == Some("lottery"))
            .then(|| progress.lottery_scope(config, self.filling()))
    }
}

fn advance_fill(progress: &mut Progress, template: Option<&Snapshot>, now: DateTime<Utc>) -> bool {
    template.is_some_and(|rest| {
        room_criteria::kind(&rest.config)
            .is_some_and(|kind| progress.advance_fill(kind, &rest.name, &rest.config, now))
    })
}

fn preserve_round(config: &Value, round: &mut Option<Round>) {
    if round.is_some() || room_criteria::kind(config) != Some("lottery") {
        return;
    }
    let plan = Plan::read(config);
    let slot = match plan.scope {
        "fansClubOnly" => Slot::Paid,
        "freeOnly" => Slot::Free,
        _ => return,
    };
    let mut state = Round::seeded().unwrap_or_default();
    state.set_slot(slot);
    *round = Some(state);
}
