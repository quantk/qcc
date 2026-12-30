//! What people say about a change on its code host, and the threads of its review: the
//! discussions there, what the pre-review found and what the user asked.
//!
//! The code host has the discussions, so they are read again whenever somebody looks, and
//! kept beside the journal as they were last read. Known only here are the lines they were
//! about, how the code stood when a thread was closed, and what the user has seen.

use std::collections::{HashMap, HashSet};
use std::mem;
use std::path::{Path, PathBuf};

use qcc_domain::{
    ChangedFile, ClosedThread, CodePlace, CommentState, CommentSubject, DiscussionPlace, Finding,
    KeptDiscussion, KeptDiscussions, OwnSeverity, ReviewComment, ReviewDiscussion,
    ReviewDiscussions, SeenThread, Severity, Thread, ThreadId, ThreadQuestion,
};
use qcc_plugin_host::{Outcome, ReviewRequest};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    Empty, REVIEW_DISCUSSIONS_CHANGED, ReviewDiscussionsChangedNotification,
    ReviewDiscussionsParams, ReviewResolveParams, ReviewSeeParams, ReviewSetSeverityParams,
    ReviewThreadPart,
};

use super::review_comments::invalid;
use super::reviews::{ONE_TIMEOUT, ask, wrong_answer};
use super::{Command, Core, Responder, notify, now_ms, thread_not_found};
use crate::prereview::code;
use crate::review_threads::{discussion_key, finding_key};

#[derive(Default)]
pub(super) struct Discussions {
    kept: HashMap<ThreadId, KeptDiscussions>,
    reading: HashMap<ThreadId, Reading>,
    looking: HashMap<ThreadId, Looking>,
    /// What the latest look at the code of a review was after.
    looked: HashMap<ThreadId, Look>,
    /// Sent comments whose discussion the code host was asked for, once in a run.
    searched: HashSet<(ThreadId, String)>,
}

#[derive(Default)]
struct Reading {
    /// Something was changed there since it was asked: what it answers may be from before.
    outdated: bool,
    /// Goes with the answer to the list that told of news.
    discussed: Option<String>,
    waiting: Vec<Responder>,
}

#[derive(Default)]
struct Looking {
    again: bool,
}

/// What is to be found out in the code of a review.
#[derive(Clone, PartialEq)]
struct Look {
    head: String,
    base: Option<String>,
    /// The discussions whose lines are to be kept with their text.
    quote: Vec<(String, DiscussionPlace)>,
    closed: Vec<Closed>,
}

#[derive(Clone, PartialEq)]
struct Closed {
    key: String,
    at: Option<u64>,
    place: Option<CodePlace>,
    /// The discussion of `quote` whose lines it is about, while they are not known.
    of: Option<String>,
}

struct Seen {
    quoted: Vec<(String, CodePlace)>,
    /// Whether the lines of each closed thread are in the code.
    standing: HashSet<String>,
}

/// The place `code` was taken from is the one the code host names now.
fn quotes(code: &CodePlace, place: &DiscussionPlace) -> bool {
    let Some((first, last)) = &place.lines else { return true };
    let ends = |line: Option<&qcc_domain::QuotedLine>, end: &qcc_domain::DiffLine| {
        line.is_some_and(|line| {
            end.new.is_none_or(|new| line.new == Some(new))
                && end.old.is_none_or(|old| line.old == Some(old))
        })
    };
    // A long place is quoted from its beginning only.
    code.path == place.path
        && ends(code.lines.first(), first)
        && (code.lines.len() >= code::LINES_MAX || ends(code.lines.last(), last))
}

fn merged(before: &KeptDiscussions, read: ReviewDiscussions, now: u64) -> KeptDiscussions {
    let mut known: HashMap<&str, &KeptDiscussion> =
        before.discussions.iter().map(|kept| (kept.discussion.id.as_str(), kept)).collect();
    let first = before.read_at.is_none();
    let mut seen = before.seen.clone();
    let discussions = read.discussions.into_iter().map(|discussion| {
        if first {
            // What was said before qcc looked is no news, but for answers to the user.
            let mine = discussion.notes.iter().filter(|note| note.mine).map(|note| note.at).max();
            let until = mine.unwrap_or_else(|| discussion.latest_at());
            seen.entry(discussion_key(&discussion.id))
                .or_insert_with(|| SeenThread { until, ..SeenThread::default() });
        }
        let code = known.remove(discussion.id.as_str()).and_then(|kept| kept.code.clone());
        KeptDiscussion { discussion, code }
    });
    let discussions = discussions.collect();
    KeptDiscussions {
        read_at: Some(now),
        problem: None,
        head: read.head,
        cut: read.cut,
        comments_blocked: read.comments_blocked,
        discussions,
        seen,
        ..before.clone()
    }
}

/// The discussion a sent comment is in, by the note it became.
fn discussion_with<'a>(kept: &'a KeptDiscussions, comment: &ReviewComment) -> Option<&'a str> {
    let posted = comment.posted()?;
    let found = kept.discussions.iter().find(|kept| kept.discussion.has_note(&posted.id))?;
    Some(&found.discussion.id)
}

impl Core {
    pub(super) fn discussions_of(&self, id: &ThreadId) -> KeptDiscussions {
        if let Some(kept) = self.discussions.kept.get(id) {
            return kept.clone();
        }
        self.store
            .discussions(id)
            .unwrap_or_else(|error| {
                tracing::warn!(thread = %id, %error, "cannot read the discussions of a review");
                None
            })
            .unwrap_or_default()
    }

    /// Keep them, and tell those who watch if there is something new in them.
    fn keep_discussions(&mut self, id: &ThreadId, kept: KeptDiscussions) {
        let before = self.discussions_of(id);
        if before == kept {
            return;
        }
        if let Err(error) = self.store.save_discussions(id, &kept) {
            tracing::warn!(thread = %id, %error, "cannot keep the discussions of a review");
        }
        let news = KeptDiscussions { read_at: before.read_at, ..kept.clone() } != before;
        self.discussions.kept.insert(id.clone(), kept);
        if news {
            self.watchers.retain(|watcher| {
                let subscription = watcher.subscription;
                let thread_id = id.clone();
                let params = ReviewDiscussionsChangedNotification { subscription, thread_id };
                notify(&watcher.out, REVIEW_DISCUSSIONS_CHANGED, params)
            });
        }
    }

    pub(super) fn change_discussions(
        &mut self,
        id: &ThreadId,
        change: impl FnOnce(&mut KeptDiscussions),
    ) {
        let mut kept = self.discussions_of(id);
        change(&mut kept);
        self.keep_discussions(id, kept);
    }

    pub(super) fn a_review(&self, id: &ThreadId) -> Result<&Thread, RpcError> {
        let thread = self.supervisor.thread(id).ok_or_else(|| thread_not_found(id))?;
        if thread.review.is_none() {
            return Err(invalid(format!("thread {id} is not a review")));
        }
        Ok(thread)
    }

    /// Whether the code host of a review can be asked for its discussions. A plugin that is
    /// not running may have them: that is told as a failure of the read.
    fn has_discussions(&self, thread: &Thread) -> bool {
        let Some(review) = thread.review.as_ref().filter(|_| !thread.archived) else {
            return false;
        };
        let mut sources = self.host.review_sources();
        sources
            .find(|(plugin, _)| plugin.id() == review.plugin)
            .is_none_or(|(_, info)| info.discusses)
    }

    pub(super) fn review_discussions(&mut self, p: ReviewDiscussionsParams, responder: Responder) {
        let ReviewDiscussionsParams { thread_id: id, fresh } = p;
        let asked = match self.a_review(&id) {
            Ok(thread) => fresh && self.has_discussions(thread),
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        if asked {
            return self.read_discussions(&id, None, Some(responder));
        }
        responder.reply(Ok(self.discussions_of(&id)));
        self.look_at_code(&id);
    }

    /// Read them again, or wait for the reading under way.
    fn read_discussions(
        &mut self,
        id: &ThreadId,
        discussed: Option<String>,
        responder: Option<Responder>,
    ) {
        if let Some(reading) = self.discussions.reading.get_mut(id) {
            reading.waiting.extend(responder);
            return;
        }
        let waiting = responder.into_iter().collect();
        self.begin_reading(id, Reading { outdated: false, discussed, waiting });
    }

    /// Something was changed there. What is being read may be from before that.
    pub(super) fn discussions_outdated(&mut self, id: &ThreadId) {
        if let Some(reading) = self.discussions.reading.get_mut(id) {
            reading.outdated = true;
        } else if self.supervisor.thread(id).is_some_and(|thread| self.has_discussions(thread)) {
            self.read_discussions(id, None, None);
        }
    }

    /// The review went on to another commit, and with it what its threads are about.
    pub(super) fn discussions_moved(&mut self, id: &ThreadId) {
        self.look_at_code(id);
        self.discussions_outdated(id);
    }

    /// Answered once they are read, or could not be: an agent is about to be told of them.
    pub(super) fn read_before_telling(
        &mut self,
        id: &ThreadId,
    ) -> impl Future<Output = ()> + use<> {
        let (responder, read) = Responder::internal();
        if self.supervisor.thread(id).is_some_and(|thread| self.has_discussions(thread)) {
            self.read_discussions(id, None, Some(responder));
        }
        async move {
            let _ = read.await;
        }
    }

    fn begin_reading(&mut self, id: &ThreadId, reading: Reading) {
        self.discussions.reading.insert(id.clone(), reading);
        let review = self.supervisor.thread(id).and_then(|thread| thread.review.clone());
        let asked = review.map(|review| (self.review_source(&review.plugin), review.id));
        let (id, commands) = (id.clone(), self.commands.clone());
        tokio::spawn(async move {
            let read = match asked {
                Some((Ok(plugin), review)) => {
                    let request = ReviewRequest::Discussions { id: review };
                    match ask(&plugin, request, ONE_TIMEOUT).await {
                        Ok(Outcome::ReviewDiscussions(read)) => Ok(read),
                        Ok(other) => Err(wrong_answer(&plugin, &other)),
                        Err(error) => Err(error),
                    }
                }
                Some((Err(error), _)) => Err(error.message),
                None => Err("the review is gone".to_owned()),
            };
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.discussions_read(&id, read);
            })));
        });
    }

    fn discussions_read(&mut self, id: &ThreadId, read: Result<ReviewDiscussions, String>) {
        let Some(mut reading) = self.discussions.reading.remove(id) else { return };
        if mem::take(&mut reading.outdated) && read.is_ok() {
            return self.begin_reading(id, reading);
        }
        let mut kept = self.discussions_of(id);
        match read {
            Ok(read) => {
                kept = merged(&kept, read, now_ms());
                kept.discussed = reading.discussed.or(kept.discussed);
                kept.me =
                    kept.speaker().map(str::to_owned).or(kept.me).or_else(|| self.name_there(id));
            }
            Err(problem) => kept.problem = Some(problem),
        }
        if self.supervisor.thread(id).is_some() {
            self.keep_discussions(id, kept);
            self.join_discussions(id);
            self.look_at_code(id);
        }
        let kept = self.discussions_of(id);
        for responder in reading.waiting {
            responder.reply(Ok(&kept));
        }
    }

    /// What the user is called on the server of a review, as others from there tell.
    fn name_there(&self, id: &ThreadId) -> Option<String> {
        let server = |thread: &Thread| {
            let review = thread.review.as_ref()?;
            let (scheme, rest) = review.url.split_once("://")?;
            let host = rest.split('/').next()?;
            Some((review.plugin.clone(), scheme.to_owned(), host.to_owned()))
        };
        let here = server(self.supervisor.thread(id)?)?;
        let there =
            self.supervisor.threads().filter(|thread| server(thread).as_ref() == Some(&here));
        there
            .filter(|thread| thread.id != *id)
            .find_map(|thread| self.discussions_of(&thread.id).me)
    }

    /// A list of reviews came in: read the discussions of those with something new in them.
    pub(super) fn reviews_listed(&mut self, plugin: &str, listed: &[(String, String)]) {
        let reviews = self.supervisor.threads().filter_map(|thread| {
            let review = thread.review.as_ref().filter(|review| review.plugin == plugin)?;
            let (_, discussed) = listed.iter().find(|(id, _)| *id == review.id)?;
            let known = self.discussions_of(&thread.id).discussed;
            let news = known.as_ref() != Some(discussed) && self.has_discussions(thread);
            news.then(|| (thread.id.clone(), discussed.clone()))
        });
        for (id, discussed) in reviews.collect::<Vec<_>>() {
            self.read_discussions(&id, Some(discussed), None);
        }
    }

    /// Find the discussions of the comments sent from here, so that each is one thread with
    /// what it was sent from.
    fn join_discussions(&mut self, id: &ThreadId) {
        let kept = self.discussions_of(id);
        if kept.read_at.is_none() || kept.problem.is_some() {
            return;
        }
        let comments = self.supervisor.thread(id).map(|thread| thread.review_comments.clone());
        for comment in comments.unwrap_or_default() {
            if comment.posted().is_none_or(|posted| posted.discussion.is_some()) {
                continue;
            }
            match discussion_with(&kept, &comment).map(str::to_owned) {
                Some(discussion) => self.join_discussion(id, comment, None, discussion),
                None => self.search_discussion(id, &comment),
            }
        }
    }

    fn join_discussion(
        &mut self,
        id: &ThreadId,
        mut comment: ReviewComment,
        note: Option<String>,
        discussion: String,
    ) {
        if let CommentState::Sent { posted, .. } = &mut comment.state {
            posted.discussion = Some(discussion);
            posted.id = note.unwrap_or_else(|| mem::take(&mut posted.id));
            self.record_comment(id, comment);
        }
    }

    /// One sent among several may be known by the draft it was, not by the note it became.
    fn search_discussion(&mut self, id: &ThreadId, comment: &ReviewComment) {
        let Some(thread) = self.supervisor.thread(id) else { return };
        let CommentState::Sent { at, .. } = &comment.state else { return };
        let Some(review) = &thread.review else { return };
        let Ok(plugin) = self.review_source(&review.plugin) else { return };
        let others = thread.review_comments.iter().filter(|other| other.id != comment.id);
        let request = ReviewRequest::FindComment {
            id: review.id.clone(),
            text: comment.sent_text(),
            since: *at,
            known: others.filter_map(|other| Some(other.posted()?.id.clone())).collect(),
        };
        let name = comment.id.clone();
        if !self.discussions.searched.insert((id.clone(), name.clone())) {
            return;
        }
        let (id, commands) = (id.clone(), self.commands.clone());
        tokio::spawn(async move {
            let Ok(Outcome::ReviewCommentFound(Some(found))) =
                ask(&plugin, request, ONE_TIMEOUT).await
            else {
                return;
            };
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                let Some(thread) = core.supervisor.thread(&id) else { return };
                let mut others = thread.review_comments.iter().filter(|other| other.id != name);
                // Two with the same words are not both the one that was found.
                let taken = others.any(|other| other.posted().is_some_and(|p| p.id == found.id));
                let comment = core.known_comment(&id, &name).cloned();
                let kept = core.discussions_of(&id);
                let known = kept.discussions.iter().find(|k| k.discussion.has_note(&found.id));
                let discussion = found.discussion.or(known.map(|k| k.discussion.id.clone()));
                if let (Some(comment), Some(discussion), false) = (comment, discussion, taken) {
                    core.join_discussion(&id, comment, Some(found.id), discussion);
                    core.look_at_code(&id);
                }
            })));
        });
    }

    /// The discussion that is one thread with what these comments of the review are about.
    pub(super) fn discussion_about(
        &self,
        review: &Thread,
        is_about: impl Fn(&ReviewComment) -> bool,
        finding: Option<&Finding>,
    ) -> Option<String> {
        let mut sent = review.review_comments.iter().filter(|comment| is_about(comment));
        sent.find_map(|comment| comment.posted()?.discussion.clone())
            .or_else(|| finding?.discussion.clone())
    }

    pub(super) fn discussion_of_question(
        &self,
        review: &Thread,
        id: &ThreadId,
        question: &ThreadQuestion,
    ) -> Option<String> {
        let finding = question.finding.as_ref();
        let known = finding.and_then(|asked| self.finding(&review.id, &asked.id).ok());
        let is_about = |comment: &ReviewComment| match &comment.subject {
            CommentSubject::Finding { finding: of } => {
                finding.is_some_and(|asked| asked.id == of.id)
            }
            CommentSubject::Question { thread, .. } => thread == id,
            CommentSubject::Own { .. } => question.about_comment.as_ref() == Some(&comment.id),
            CommentSubject::Discussion { .. } => false,
        };
        question
            .discussion
            .clone()
            .or_else(|| self.discussion_about(review, is_about, known.as_ref()))
    }

    pub(super) fn review_resolve(&mut self, p: ReviewResolveParams, responder: Responder) {
        let ReviewResolveParams { thread_id: id, discussion, resolved } = p;
        let asked = self.check_open(&id).and_then(|()| {
            let review = self.a_review(&id)?.review.as_ref();
            let kept = self.discussions_of(&id);
            let known = kept.discussion(&discussion);
            let known = known.ok_or_else(|| invalid("the discussion is not there any more"))?;
            if !known.discussion.may_resolve {
                return Err(invalid("the code host does not let you resolve this discussion"));
            }
            let review = review.ok_or_else(|| thread_not_found(&id))?;
            Ok((self.review_source(&review.plugin)?, review.id.clone()))
        });
        let (plugin, review) = match asked {
            Ok(asked) => asked,
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let request = ReviewRequest::Resolve { id: review, discussion, resolved };
            let answer = match ask(&plugin, request, ONE_TIMEOUT).await {
                Ok(Outcome::ReviewDiscussion(now)) => Ok(now),
                Ok(other) => Err(wrong_answer(&plugin, &other)),
                Err(error) => Err(error),
            };
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                responder.reply(core.resolved(&id, answer.map(|now| *now)));
            })));
        });
    }

    fn resolved(
        &mut self,
        id: &ThreadId,
        answer: Result<ReviewDiscussion, String>,
    ) -> Result<KeptDiscussions, RpcError> {
        let answered = answer.map(|now| {
            self.change_discussions(id, |kept| {
                let mut known = kept.discussions.iter_mut();
                if let Some(known) = known.find(|known| known.discussion.id == now.id) {
                    known.discussion = now;
                }
            });
            self.look_at_code(id);
        });
        // It may be another than the one here now: somebody else was faster, or deleted it.
        self.discussions_outdated(id);
        answered.map_err(|message| RpcError::new(codes::PLUGIN_ERROR, message))?;
        Ok(self.discussions_of(id))
    }

    pub(super) fn review_see(&mut self, p: ReviewSeeParams) -> Result<KeptDiscussions, RpcError> {
        let id = &p.thread_id;
        let review = self.a_review(id)?.review.as_ref();
        let head = review.map(|review| review.head.clone()).unwrap_or_default();
        let key = p.about.key();
        self.change_discussions(id, |kept| {
            let discussion = kept.discussions.iter().find(|kept| {
                matches!(&p.about, qcc_protocol::methods::ReviewCommentAbout::Discussion(id)
                    if *id == kept.discussion.id)
            });
            let latest = discussion.map_or(0, |kept| kept.discussion.latest_at());
            let before = kept.seen.get(&key).cloned().unwrap_or_default();
            let at = now_ms();
            let sees = |part| p.part.is_none_or(|seen| seen == part);
            let until = if sees(ReviewThreadPart::Host) { latest } else { before.until };
            let heard = before.agent_at.unwrap_or(before.at);
            let agent_at = Some(if sees(ReviewThreadPart::Agent) { at } else { heard });
            kept.seen.insert(key, SeenThread { until, head, at, agent_at });
        });
        Ok(self.discussions_of(id))
    }

    pub(super) fn review_set_severity(
        &mut self,
        p: ReviewSetSeverityParams,
    ) -> Result<KeptDiscussions, RpcError> {
        self.check_open(&p.thread_id)?;
        self.set_severity(&p.thread_id, &p.about.key(), p.severity)?;
        Ok(self.discussions_of(&p.thread_id))
    }

    /// The user says how serious the thread is that goes by `name`.
    pub(super) fn set_severity(
        &mut self,
        id: &ThreadId,
        name: &str,
        severity: Option<Severity>,
    ) -> Result<(), RpcError> {
        let kept = self.discussions_of(id);
        let threads = self.threads_of(self.a_review(id)?, &kept);
        let mut named = threads.into_iter().filter(|t| t.names.iter().any(|known| known == name));
        let thread = named.next().ok_or_else(|| invalid("the thread is not there any more"))?;
        let before = thread.own_severity(&kept).map(|own| own.at);
        let agents = thread.finding.map(|finding| finding.severity);
        let finding = thread.finding.cloned().map(Box::new);
        // What was said at once is under several names, so no two are of the same moment.
        let last = kept.severities.values().map(|own| own.at).max();
        let at = last.map_or(0, |last| last + 1).max(now_ms());
        let found = self.a_review(id)?.prereview.iter().flat_map(|prereview| prereview.findings());
        let found: Vec<&str> = found.map(|finding| finding.id.as_str()).collect();
        // A finding the agent has no more may be there only for what the user said of it.
        let is_held = thread.finding.is_some_and(|finding| !found.contains(&finding.id.as_str()))
            && thread.questions.is_empty()
            && thread.comments.is_empty()
            && thread.discussion.is_none();
        let own = (severity != agents || is_held).then_some(OwnSeverity { severity, at, finding });
        let names = thread.names;
        self.change_discussions(id, |kept| {
            // What was said along with it under a name the thread has no more goes too.
            kept.severities.retain(|name, own| !names.contains(name) && Some(own.at) != before);
            if let Some(own) = own {
                kept.severities.extend(names.into_iter().map(|name| (name, own.clone())));
            }
        });
        Ok(())
    }

    /// A thread is about to lose its finding, and with it a name it may have been given its
    /// severity under: put that under all it has.
    pub(super) fn keep_severities(&mut self, id: &ThreadId) {
        let kept = self.discussions_of(id);
        let Some(thread) = self.supervisor.thread(id) else { return };
        let named = self.threads_of(thread, &kept).into_iter().flat_map(|thread| {
            let own = thread.own_severity(&kept).cloned();
            thread.names.into_iter().filter_map(move |name| Some((name, own.clone()?)))
        });
        let named: Vec<(String, OwnSeverity)> = named.collect();
        self.change_discussions(id, |kept| kept.severities.extend(named));
    }

    /// The threads of the review that are closed.
    fn closed_threads(&self, thread: &Thread, kept: &KeptDiscussions) -> Vec<Closed> {
        let dismissed = thread.prereview.iter().flat_map(|prereview| &prereview.dismissed);
        let findings = dismissed.map(|finding| Closed {
            key: finding_key(&finding.id),
            at: None,
            place: finding.place.clone(),
            of: None,
        });
        let questions = self.questions_of(&thread.id).filter_map(|asked| {
            let question = asked.question.as_ref()?;
            let key = match &question.about_comment {
                Some(comment) => format!("comment:{comment}"),
                None => format!("question:{}", asked.id),
            };
            (question.done && question.is_asked()).then(|| Closed {
                key,
                at: None,
                place: question.place.clone(),
                of: None,
            })
        });
        let resolved = kept.discussions.iter().filter(|kept| kept.discussion.is_resolved());
        let discussions = resolved.map(|kept| {
            let id = &kept.discussion.id;
            let sent = || {
                let mut comments = thread.review_comments.iter();
                comments.find(|comment| {
                    comment.posted().is_some_and(|posted| posted.discussion.as_ref() == Some(id))
                })
            };
            Closed {
                key: discussion_key(id),
                at: kept.discussion.resolution.as_ref().and_then(|resolution| resolution.at),
                place: kept.code.clone().or_else(|| sent()?.place().cloned()),
                of: Some(id.clone()),
            }
        });
        findings.chain(questions).chain(discussions).collect()
    }

    /// Find in the code of the review what there is to know of its threads: the lines the
    /// discussions are about, and whether those of the closed ones have changed.
    pub(super) fn look_at_code(&mut self, id: &ThreadId) {
        let Some(thread) = self.supervisor.thread(id) else { return };
        let Some(review) = thread.review.as_ref().filter(|_| !thread.archived) else { return };
        // It is looked again once the files are those of the other commit.
        if self.sessions.get(id).is_some_and(|session| session.updating) {
            return;
        }
        let kept = self.discussions_of(id);
        let closed = self.closed_threads(thread, &kept);
        let quote = kept.discussions.iter().filter_map(|kept| {
            let place = kept.discussion.place.as_ref()?;
            let here = place.lines.is_some() && place.head.as_ref() == Some(&review.head);
            let known = kept.code.as_ref().is_some_and(|code| quotes(code, place));
            (here && !known).then(|| (kept.discussion.id.clone(), place.clone()))
        });
        let look = Look {
            head: review.head.clone(),
            base: review.base.clone(),
            quote: quote.collect(),
            closed,
        };
        let root = PathBuf::from(&thread.cwd);

        self.change_discussions(id, |kept| {
            kept.closed.retain(|key, was| {
                let mut now = look.closed.iter();
                now.any(|now| now.key == *key && now.at.is_none_or(|at| at == was.at))
            });
        });
        if (look.quote.is_empty() && look.closed.is_empty())
            || self.discussions.looked.get(id) == Some(&look)
        {
            return;
        }
        if let Some(looking) = self.discussions.looking.get_mut(id) {
            looking.again = true;
            return;
        }
        self.discussions.looking.insert(id.clone(), Looking::default());
        let quoted = look.quote.iter().flat_map(|(_, place)| {
            [Some(place.path.clone()), place.old_path.clone()].into_iter().flatten()
        });
        let places = look.closed.iter().filter_map(|closed| closed.place.as_ref());
        let places =
            places.flat_map(|place| [Some(place.path.clone()), place.old_path.clone()]).flatten();
        let mut paths: Vec<String> = quoted.chain(places).collect();
        paths.sort();
        paths.dedup();
        let change = self.change_under_review(id, paths);
        let (id, commands) = (id.clone(), self.commands.clone());
        tokio::spawn(async move {
            let seen = match change.await {
                Ok((changes, diff)) => {
                    let look = look.clone();
                    let look = move || see(&look, &root, &changes.files, &diff);
                    tokio::task::spawn_blocking(look).await.ok()
                }
                // The files may not be there yet.
                Err(error) => {
                    tracing::debug!(thread = %id, error = error.message, "no code to look at");
                    None
                }
            };
            let _ = commands.send(Command::Continue(Box::new(move |core: &mut Core| {
                core.looked_at_code(&id, look, seen);
            })));
        });
    }

    fn looked_at_code(&mut self, id: &ThreadId, look: Look, seen: Option<Seen>) {
        let again = self.discussions.looking.remove(id).is_some_and(|looking| looking.again);
        let now = self.supervisor.thread(id).and_then(|thread| thread.review.as_ref());
        let same = now.is_some_and(|review| review.head == look.head);
        if let Some(seen) = seen.filter(|_| same) {
            self.change_discussions(id, |kept| {
                for (discussion, code) in seen.quoted {
                    let mut known = kept.discussions.iter_mut();
                    if let Some(known) = known.find(|known| known.discussion.id == discussion) {
                        known.code = Some(code);
                    }
                }
                for closed in &look.closed {
                    let stands = seen.standing.contains(&closed.key);
                    let entry = kept.closed.entry(closed.key.clone());
                    let known = entry.or_insert_with(|| ClosedThread {
                        at: closed.at.unwrap_or_else(now_ms),
                        head: look.head.clone(),
                        stood: stands,
                        changed: false,
                    });
                    known.changed = known.stood && !stands;
                }
            });
            self.discussions.looked.insert(id.clone(), look);
            // One that was opened again meanwhile is not closed.
            return self.look_at_code(id);
        }
        if again || !same {
            self.look_at_code(id);
        }
    }
}

fn see(look: &Look, root: &Path, changed: &[ChangedFile], diff: &str) -> Seen {
    let files = code::Files::new(root, changed, diff);
    let quoted = look.quote.iter().filter_map(|(id, place)| {
        let (first, last) = place.lines.as_ref()?;
        Some((id.clone(), files.quote(&place.path, first, last)?))
    });
    let quoted: Vec<(String, CodePlace)> = quoted.collect();
    let standing = look.closed.iter().filter(|closed| {
        let mut quoted = quoted.iter();
        let now = closed.of.as_ref().and_then(|of| Some(&quoted.find(|(id, _)| id == of)?.1));
        now.or(closed.place.as_ref()).is_some_and(|place| files.has(place))
    });
    let standing = standing.map(|closed| closed.key.clone()).collect();
    Seen { quoted, standing }
}

#[cfg(test)]
mod tests {
    use qcc_domain::{DiffLine, DiscussionNote, QuotedLine};

    use super::*;

    fn discussion(id: &str, notes: &[(bool, u64)]) -> ReviewDiscussion {
        let note = |(at, (mine, time)): (usize, &(bool, u64))| DiscussionNote {
            id: format!("{id}-{at}"),
            author: "priya".into(),
            mine: *mine,
            text: "Why?".into(),
            at: *time,
            url: String::new(),
        };
        ReviewDiscussion {
            id: id.into(),
            notes: notes.iter().enumerate().map(note).collect(),
            place: None,
            resolution: None,
            may_resolve: true,
            may_reply: true,
        }
    }

    fn read(discussions: Vec<ReviewDiscussion>) -> ReviewDiscussions {
        ReviewDiscussions { head: Some("abc".into()), discussions, ..ReviewDiscussions::default() }
    }

    #[test]
    fn at_first_only_answers_to_the_user_are_news() {
        let first = read(vec![
            discussion("theirs", &[(false, 1), (false, 5)]),
            discussion("answered", &[(true, 2), (false, 6)]),
        ]);
        let kept = merged(&KeptDiscussions::default(), first, 10);
        assert_eq!(kept.seen["discussion:theirs"].until, 5);
        assert_eq!(kept.seen["discussion:answered"].until, 2);
        // One begun since is news as a whole.
        let kept = merged(&kept, read(vec![discussion("new", &[(false, 7)])]), 11);
        assert!(!kept.seen.contains_key("discussion:new"));
    }

    #[test]
    fn a_new_reading_keeps_the_lines_there_were() {
        let code = CodePlace {
            path: "a".into(),
            old_path: None,
            lines: vec![QuotedLine { old: None, new: Some(3), text: "x()".into() }],
            before: Vec::new(),
            after: Vec::new(),
            selected: None,
        };
        let mut kept =
            merged(&KeptDiscussions::default(), read(vec![discussion("d", &[(false, 1)])]), 1);
        kept.discussions[0].code = Some(code.clone());
        let kept = merged(&kept, read(vec![discussion("d", &[(false, 1), (false, 2)])]), 2);
        assert_eq!(kept.discussions[0].code, Some(code.clone()));

        let at = |path: &str, new| DiscussionPlace {
            path: path.into(),
            old_path: None,
            lines: Some((DiffLine { old: None, new }, DiffLine { old: None, new })),
            head: None,
        };
        assert!(quotes(&code, &at("a", Some(3))));
        assert!(!quotes(&code, &at("a", Some(4))) && !quotes(&code, &at("b", Some(3))));
    }
}
