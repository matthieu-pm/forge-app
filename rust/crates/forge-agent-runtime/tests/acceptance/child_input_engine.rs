//! Child requests are public on the parent run. The journal stores the private
//! operation binding so that replay and concurrent siblings address the same work.
use super::*;
use forge_agent_runtime::engine::InputDelivery;

#[derive(Default)]
struct ChildEffects(Mutex<Vec<(String, Request)>>);

#[async_trait]
impl Capabilities for ChildEffects {
    async fn call(&self, channel: &Channel, request: Request) -> Result<Value> {
        assert_eq!(request.id, "teams.update");
        self.0
            .lock()
            .unwrap()
            .push((channel.run_id().to_owned(), request));
        Ok(
            json!({"id":RUN,"slug":"forge","identifier":"FOR","name":"Renamed","timezone":"Europe/Paris","description":"Fixture"}),
        )
    }
}

struct ChildModel {
    tasks: Vec<&'static str>,
    prompts: Mutex<Vec<(String, String)>>,
}
#[async_trait]
impl Model for ChildModel {
    async fn generate(
        &self,
        _: &Channel,
        turn: Turn<'_>,
        _: &Cancellation,
        _: &mut dyn Sink,
    ) -> Result<Completion> {
        let user = turn.prompt.iter().find(|m| m["role"] == "user").unwrap();
        let first = user["content"][0]["text"].as_str().unwrap();
        let task = first
            .split_once("Caller message:\n")
            .map_or("parent", |(_, task)| task);
        self.prompts
            .lock()
            .unwrap()
            .push((task.to_owned(), json!(turn.prompt).to_string()));
        let initial = !turn.prompt.iter().any(|v| v["role"] == "assistant");
        let content = if !initial || task == "idle" {
            vec![json!({"type":"text","text":format!("Finished {task}.")})]
        } else {
            match task {
                "parent"=>self.tasks.iter().map(|task| json!({"type":"tool-call","toolName":"agent","toolCallId":format!("delegate-{task}"),"input":{"message":task}})).collect(),
                "write"=>vec![call("update_team",json!({"slug":"forge","settings":{"name":"Renamed"}}))],
                "limit"=>vec![call("todo",json!({"todos":[]}))],
                _=>vec![question("reused-provider-id",json!({"prompt":format!("Question for {task}?")}))],
            }
        };
        let finish = if content.iter().any(|p| p["type"] == "tool-call") {
            Finish::ToolCalls
        } else {
            Finish::Stop
        };
        Ok(Completion {
            content,
            finish,
            usage: json!({"inputTokens":if task=="limit" && initial {55}else{1},"outputTokens":1,"cacheReadTokens":null,"cacheWriteTokens":null,"reasoningTokens":null}),
        })
    }
}

struct Fixture {
    channel: Channel,
    state: State,
    engine: Engine,
    journal: Memory,
    model: Arc<ChildModel>,
    effects: Arc<ChildEffects>,
}
impl Fixture {
    async fn parked(tasks: Vec<&'static str>) -> Self {
        let channel = make_channel("owner");
        let mut state = initial(&channel);
        let journal = Memory::new(state.clone());
        let model = Arc::new(ChildModel {
            tasks,
            prompts: Mutex::new(vec![]),
        });
        let effects = Arc::new(ChildEffects::default());
        let mut engine = Engine::new(
            model.clone(),
            Arc::new(Executor {
                capabilities: effects.clone(),
                sandbox: None,
                features: Features::default(),
            }),
        );
        engine.max_input_tokens = 100;
        assert_eq!(
            engine
                .drive(
                    &channel,
                    &mut state,
                    &journal,
                    &Cancellation::default(),
                    deadline()
                )
                .await
                .unwrap(),
            Phase::Waiting
        );
        Self {
            channel,
            state,
            engine,
            journal,
            model,
            effects,
        }
    }
    async fn drive(&mut self) -> Phase {
        self.engine
            .drive(
                &self.channel,
                &mut self.state,
                &self.journal,
                &Cancellation::default(),
                deadline(),
            )
            .await
            .unwrap()
    }
    async fn answer(&mut self, responses: &[Value]) {
        self.engine
            .resume_questions(&self.channel, &mut self.state, &self.journal, responses)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn sibling_questions_survive_restore_and_only_explicit_replies_reach_the_selected_child() {
    let mut f = Fixture::parked(vec!["one", "two"]).await;
    let requests = f.state.pending_questions();
    assert_eq!(requests.len(), 2);
    let ids: Vec<_> = requests
        .iter()
        .map(|r| r["requestId"].as_str().unwrap().to_owned())
        .collect();
    assert_ne!(ids[0], ids[1]);
    for (id, request) in ids.iter().zip(requests) {
        assert!(uuid::Uuid::parse_str(id).is_ok());
        assert_eq!(request["action"]["callId"], *id);
    }
    let public = json!(f.journal.events.lock().unwrap().clone()).to_string();
    assert!(!public.contains("reused-provider-id"));
    let other = successor("owner", "workspace", "openai");
    let Some(InputDelivery::Deferred { owner, .. }) = f
        .state
        .compose_input(
            &other,
            json!({"role":"user","content":"Parent follow-up only."}),
            false,
        )
        .unwrap()
    else {
        panic!("composer should stay with the parent")
    };
    f.state = State::restore(owner.snapshot(), &f.channel).unwrap();
    f.journal = Memory::new(f.state.clone());
    let first = json!({"requestId":ids[0],"text":"First answer."});
    f.answer(std::slice::from_ref(&first)).await;
    assert_eq!(f.drive().await, Phase::Waiting);
    assert_eq!(f.state.pending_questions().len(), 1);
    assert_eq!(f.state.pending_questions()[0]["requestId"], ids[1]);
    let revision = f.state.revision();
    f.answer(std::slice::from_ref(&first)).await;
    assert_eq!(f.state.revision(), revision);
    f.state = f.journal.load(&f.channel);
    f.answer(&[first, json!({"requestId":ids[1],"text":"Second answer."})])
        .await;
    assert_eq!(f.drive().await, Phase::Complete);
    assert!(f.state.pending_requests().is_empty());
    let prompts = f.model.prompts.lock().unwrap();
    for (task, answer) in [("one", "First answer."), ("two", "Second answer.")] {
        let child = prompts
            .iter()
            .filter(|(name, _)| name == task)
            .map(|(_, p)| p)
            .next_back()
            .unwrap();
        assert!(child.contains(answer));
        assert!(!child.contains("Parent follow-up only."));
    }
    assert!(prompts.last().unwrap().1.contains("Parent follow-up only."));
}

#[tokio::test]
async fn canonical_child_write_uses_the_grant_issuing_run_and_never_spends_it_on_a_successor() {
    for successor_run in [false, true] {
        let mut f = Fixture::parked(vec!["write"]).await;
        let request = f.state.pending_request().unwrap().to_owned();
        assert_eq!(
            f.state.issued_request(&request).unwrap()["kind"],
            "tool-approval"
        );
        let channel = if successor_run {
            successor("owner", "workspace", "openai")
        } else {
            make_channel("owner")
        };
        let origin = if successor_run {
            initial(&channel)
        } else {
            f.state.clone()
        };
        // Queue activation already proved each input's issuance, and may
        // select the final origin as its execution authority.
        let (next, _) = f
            .state
            .canonical_inputs(
                &channel,
                &origin,
                &[json!({"requestId":request,"optionId":"approve"})],
            )
            .unwrap();
        f.channel = channel;
        f.state = State::restore(next.snapshot(), &f.channel).unwrap();
        assert_eq!(f.state.decision(&request), Some(Decision::Approved));
        f.journal = Memory::new(f.state.clone());
        assert_eq!(f.drive().await, Phase::Complete);
        let effects = f.effects.0.lock().unwrap();
        if successor_run {
            assert!(effects.is_empty());
            assert!(f.model.prompts.lock().unwrap().iter().any(|(name,prompt)|name=="write" && prompt.contains("different Forge run")));
        } else {
            assert_eq!(effects.len(), 1);
            assert_eq!(effects[0].0, RUN);
            assert!(
                effects[0]
                    .1
                    .idempotency_key
                    .as_deref()
                    .unwrap()
                    .contains(RUN)
            );
        }
    }
}

#[tokio::test]
async fn declining_child_session_limit_cancels_parent_and_discards_sibling_continuations() {
    let mut f = Fixture::parked(vec!["limit", "question"]).await;
    let requests = f.state.pending_requests();
    let limit = requests
        .iter()
        .find(|r| r["kind"] == "session-limit")
        .unwrap()["requestId"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(requests.iter().any(|r| r["kind"] == "question"));
    f.engine
        .resume(
            &f.channel,
            &mut f.state,
            &f.journal,
            &limit,
            Decision::Denied,
        )
        .await
        .unwrap();
    assert_eq!(f.drive().await, Phase::Cancelled);
    assert!(f.state.pending_requests().is_empty());
    assert!(f.journal.load(&f.channel).snapshot()["children"].is_null());
    assert!(f.effects.0.lock().unwrap().is_empty());
    assert_eq!(
        f.journal
            .events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e["type"] == "turn.cancelled")
            .count(),
        1
    );
}

#[tokio::test]
async fn extending_child_budget_resumes_only_that_child_and_preserves_its_siblings_question() {
    let mut f = Fixture::parked(vec!["limit", "question"]).await;
    let requests = f.state.pending_requests();
    let limit = requests
        .iter()
        .find(|r| r["kind"] == "session-limit")
        .unwrap()["requestId"]
        .as_str()
        .unwrap()
        .to_owned();
    let question = requests
        .iter()
        .find(|r| r["kind"] == "question")
        .unwrap()
        .clone();
    f.engine
        .resume(
            &f.channel,
            &mut f.state,
            &f.journal,
            &limit,
            Decision::Approved,
        )
        .await
        .unwrap();
    assert_eq!(f.drive().await, Phase::Waiting);
    assert_eq!(f.state.pending_requests(), vec![question.clone()]);
    f.answer(&[json!({"requestId":question["requestId"],"text":"Continue."})])
        .await;
    assert_eq!(f.drive().await, Phase::Complete);
    assert_eq!(f.state.decision(&limit), Some(Decision::Approved));
}
