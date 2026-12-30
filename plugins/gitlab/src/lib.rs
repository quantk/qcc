//! GitLab beside a thread, and the merge requests that wait for the user's review.
//!
//! The panel's machinery (the thread's branch and remote, the instances and their
//! tokens, when to ask again) is `qcc-forge`'s; this plugin says what to ask
//! GitLab and how to show the answers. Nothing here is part of the core: the plugin
//! uses the `threads`, `process`, `secrets` and `http` imports any plugin may be
//! granted.
//!
//! - [`client`]: the GitLab API every feature uses: the token, URLs, errors;
//! - [`merge_requests`]: the "Merge requests" panel;
//! - [`review`]: a merge request reviewed in that panel;
//! - [`inbox`]: the merge requests for the app's list of reviews;
//! - [`errand`]: what the user does to a merge request from there, one request after
//!   another: [`comments`] to the author by themselves, those they [`submit`] together,
//!   by way of [`drafts`], the [`approval`], and the [`discussions`].
//!
//! Another feature is a module of its own with a [`qcc_forge::Source`] and a
//! tracker here, which the hooks below pass events on to.

mod approval;
mod client;
mod comments;
mod discussions;
mod drafts;
mod errand;
mod inbox;
mod merge_requests;
mod review;
mod submit;

use qcc_forge::{Tracker, instances, tracker};
use qcc_plugin_sdk::prelude::*;

use approval::Decide;
use client::FORGE;
use drafts::{Begun, TakeAway, Then};
use errand::{Errands, Next, Place};
use inbox::Inbox;
use merge_requests::MergeRequests;
use review::{Env, Review};
use submit::Batch;

struct Gitlab {
    merge_requests: Tracker<MergeRequests>,
    review: Review,
    inbox: Inbox,
    errands: Errands,
}

impl Default for Gitlab {
    fn default() -> Self {
        Self {
            merge_requests: Tracker::new(MergeRequests),
            review: Review::default(),
            inbox: Inbox::default(),
            errands: Errands::default(),
        }
    }
}

impl Gitlab {
    fn begin<T>(
        &mut self,
        id: &str,
        first: impl FnOnce(&Place, bool) -> Result<Next, String>,
    ) -> Result<Reply<T>, String> {
        self.errands.begin(&self.merge_requests.instances()?, id, first)
    }

    /// The panel of the thread's merge requests, with a way to open any other one.
    fn list(&mut self, thread: &str, action: Option<&str>) -> String {
        let list = match action {
            Some(action) => self.merge_requests.action_node(thread, action),
            None => self.merge_requests.render_node(thread),
        };
        let open = qcc_plugin_sdk::ui::input(
            "Review another: 42, !42 or a merge request's link",
            "Review",
            format!("{}open-input", review::ACTION),
        );
        qcc_plugin_sdk::ui::stack([list, open]).to_json()
    }
}

/// The daemon behind the review's [`review::Host`].
struct Daemon<'a> {
    panel: &'a mut Tracker<MergeRequests>,
}

impl review::Host for Daemon<'_> {
    fn token(&self, name: &str, thread: &str) -> Result<Option<String>, String> {
        secrets::get(name, Some(thread))
    }

    fn send(&mut self, request: qcc_plugin_sdk::http::Request) -> Result<u64, String> {
        qcc_plugin_sdk::http::send(&request)
    }

    fn token_works(&mut self, instance: &str, token: &str) {
        self.panel.refusals.forget(instance, token);
    }

    fn read(&self, key: &str) -> Option<Vec<u8>> {
        kv::get(key).ok().flatten()
    }

    fn write(&self, key: &str, value: Option<&[u8]>) {
        let result = match value {
            Some(value) => kv::put(key, value),
            None => kv::remove(key),
        };
        if let Err(error) = result {
            log::warn(format!("cannot keep the review's drafts: {error}"));
        }
    }

    fn tell_agent(&self, thread: &str, text: &str) -> Result<(), String> {
        threads::send(thread, text)
    }

    fn redraw(&self, thread: &str) {
        let _ = views::refresh(merge_requests::VIEW, Some(thread));
    }
}

impl Plugin for Gitlab {
    fn ui(&mut self) -> Option<&mut dyn Ui> {
        Some(self)
    }

    fn commands(&mut self) -> Option<&mut dyn Commands> {
        Some(self)
    }

    fn reviews(&mut self) -> Option<&mut dyn Reviews> {
        Some(self)
    }

    fn settings(&self) -> Vec<SettingField> {
        vec![instances::setting_field(
            &FORGE,
            tracker::SETTING,
            "Each GitLab: its base URL, and the secret with its token (read_api scope; api to send comments and approve). \
             Tokens other than GITLAB_TOKEN must be named GITLAB_…",
        )]
    }

    fn on_settings(&mut self, values: Vec<(String, String)>) {
        self.merge_requests.on_settings(&values);
        self.inbox.forget();
    }

    fn on_turn_ended(&mut self, ended: TurnEnded) {
        self.merge_requests.on_turn_ended(&ended.thread.id);
    }

    fn on_process(&mut self, event: ProcessEvent) {
        let _ = self.merge_requests.on_process(event);
    }

    fn on_http_response(&mut self, response: HttpResponse) {
        let Some(response) = self.inbox.on_http_response(&mut self.merge_requests, response) else {
            return;
        };
        let Some(response) = self.errands.on_http_response(&mut self.merge_requests, response)
        else {
            return;
        };
        if let Some(response) = self.merge_requests.on_http_response(response) {
            let mut daemon = Daemon { panel: &mut self.merge_requests };
            let _ = self.review.on_http_response(&mut daemon, response);
        }
    }

    fn on_timer(&mut self, timer: u64) {
        if !self.inbox.on_timer(timer) {
            self.merge_requests.on_timer(timer);
        }
    }
}

impl Reviews for Gitlab {
    fn info(&self) -> ReviewSourceInfo {
        Inbox::info()
    }

    fn list(&mut self, query: ReviewQuery) -> Result<Reply<ReviewList>, String> {
        self.inbox.list(&mut self.merge_requests, query)
    }

    fn get(&mut self, id: String) -> Result<Reply<ReviewDetail>, String> {
        self.inbox.get(&mut self.merge_requests, &id)
    }

    fn find(&mut self, url: String) -> Result<Reply<Option<String>>, String> {
        Ok(Reply::Now(Inbox::find(&self.merge_requests.instances()?, &url)))
    }

    fn states(&mut self, ids: Vec<String>) -> Result<Reply<Vec<(String, ReviewState)>>, String> {
        self.inbox.states(&mut self.merge_requests, &ids)
    }

    fn comment(&mut self, comment: NewReviewComment) -> Result<Reply<CommentOutcome>, String> {
        self.begin(&comment.id.clone(), |_, _| Ok(Next::ask(comments::Send::Look(comment))))
    }

    fn find_comment(
        &mut self,
        comment: LostReviewComment,
    ) -> Result<Reply<Option<PostedComment>>, String> {
        self.begin(&comment.id.clone(), |place, uploading| {
            let find = comments::Find::Me(comment);
            if uploading {
                return Ok(Next::ask(find));
            }
            // It may have got no further than a draft.
            TakeAway::before(place, Then::go(find, false))
        })
    }

    fn begun(&mut self, id: String) -> Result<Reply<Vec<BegunComment>>, String> {
        self.begin(&id, |place, uploading| {
            if uploading {
                return Ok(Next::ask(Begun::default()));
            }
            TakeAway::before(place, Then::go(Begun::default(), false))
        })
    }

    fn submit(&mut self, submission: ReviewSubmission) -> Result<Reply<SubmissionOutcome>, String> {
        self.begin(&submission.id.clone(), |place, uploading| {
            if uploading {
                return Err("comments are on their way to this merge request already".into());
            }
            TakeAway::before(place, Then::go(Batch::new(submission), true))
        })
    }

    fn approval(&mut self, id: String) -> Result<Reply<ReviewApproval>, String> {
        self.begin(&id, |_, _| Ok(Next::ask(approval::Look::Mr)))
    }

    fn approve(&mut self, approve: ReviewApprove) -> Result<Reply<ApprovalOutcome>, String> {
        let ReviewApprove { id, head } = approve;
        self.begin(&id, |_, _| Ok(Next::ask(Decide::approve(head, Outcome::ReviewApproved))))
    }

    fn take_back_approval(&mut self, id: String) -> Result<Reply<ApprovalOutcome>, String> {
        self.begin(&id, |_, _| Ok(Next::ask(Decide::take_back())))
    }

    fn discussions(&mut self, id: String) -> Result<Reply<ReviewDiscussions>, String> {
        self.begin(&id, |_, _| Ok(Next::ask(discussions::Reading::default())))
    }

    fn resolve(&mut self, resolve: ResolveDiscussion) -> Result<Reply<ReviewDiscussion>, String> {
        self.begin(&resolve.id.clone(), |_, _| Ok(Next::ask(discussions::Resolve::new(resolve))))
    }

    fn lines_url(&mut self, lines: ReviewLines) -> Result<Reply<Option<String>>, String> {
        Ok(Reply::Now(comments::lines_url(&self.merge_requests.instances()?, &lines)))
    }
}

impl Commands for Gitlab {
    fn commands(&self) -> Vec<CommandInfo> {
        vec![
            CommandInfo {
                id: "watch".into(),
                title: "Watch the merge request".into(),
                description:
                    "Wake the thread's agent when the open merge request of its branch has \
                              news: failed checks, a review or comment, a conflict. Resumes a \
                              paused watch."
                        .into(),
                thread: true,
                params: Vec::new(),
            },
            CommandInfo {
                id: "unwatch".into(),
                title: "Stop watching the merge request".into(),
                description: "Stop waking the thread's agent on news of its merge request.".into(),
                thread: true,
                params: Vec::new(),
            },
        ]
    }

    fn run(&mut self, call: CommandCall) -> Result<Reply<CommandResult>, String> {
        let thread = call.thread.ok_or("name the thread")?;
        let message = match call.command.as_str() {
            "watch" => self.merge_requests.watch(&thread)?,
            "unwatch" => self.merge_requests.unwatch(&thread),
            other => return Err(format!("unknown command {other:?}")),
        };
        Ok(Reply::Now(CommandResult { message, thread: None, data: None }))
    }
}

impl Ui for Gitlab {
    fn views(&self) -> Vec<UiViewInfo> {
        vec![UiViewInfo {
            id: merge_requests::VIEW.into(),
            title: "Merge requests".into(),
            placement: UiPlacement::ThreadPanel,
            scope: UiScope::AllThreads,
            web: None,
            icon: Some("git-pull-request".into()),
        }]
    }

    fn render(&mut self, request: UiRender) -> Result<String, String> {
        let thread = request.thread.ok_or("the merge requests view belongs to a thread")?;
        let instances = self.merge_requests.instances().unwrap_or_default();
        let context = self.merge_requests.context(&thread);
        let env = Env { instances: &instances, context: context.as_ref() };
        if let Some(review) = self.review.render(&thread, &env) {
            return Ok(review.to_json());
        }
        Ok(self.list(&thread, None))
    }

    fn action(&mut self, action: UiAction) -> Result<String, String> {
        let thread = action.thread.ok_or("the merge requests view belongs to a thread")?;
        let instances = self.merge_requests.instances().unwrap_or_default();
        let context = self.merge_requests.context(&thread);
        let env = Env { instances: &instances, context: context.as_ref() };
        if action.action.starts_with(review::ACTION) {
            let mut daemon = Daemon { panel: &mut self.merge_requests };
            let value = action.value.as_deref();
            self.review.action(&mut daemon, &thread, &env, &action.action, value);
            return Ok(match self.review.render(&thread, &env) {
                Some(review) => review.to_json(),
                None => self.list(&thread, None),
            });
        }
        Ok(self.list(&thread, Some(&action.action)))
    }
}

qcc_plugin_sdk::export_plugin!(Gitlab);
