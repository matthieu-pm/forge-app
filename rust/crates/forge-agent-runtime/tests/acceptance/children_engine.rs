use super::*;
use std::collections::BTreeMap;
use tokio::sync::Barrier;

fn delegate(id: &str, message: &str, schema: Option<Value>) -> Value {
    let mut input = json!({"message":message});
    if let Some(schema) = schema {
        input["outputSchema"] = schema;
    }
    json!({"type":"tool-call","toolCallId":id,"toolName":"agent","input":input})
}

struct Family {
    calls: Vec<Value>,
    visits: Mutex<BTreeMap<String, usize>>,
    together: Barrier,
    results: Mutex<Vec<Value>>,
}
impl Family {
    fn new(calls: Vec<Value>) -> Arc<Self> {
        Arc::new(Self {
            calls,
            visits: Mutex::new(BTreeMap::new()),
            together: Barrier::new(2),
            results: Mutex::new(vec![]),
        })
    }
    fn count(&self, name: &str) -> usize {
        self.visits.lock().unwrap().get(name).copied().unwrap_or(0)
    }
}
#[async_trait]
impl Model for Family {
    async fn generate(
        &self,
        channel: &Channel,
        turn: Turn<'_>,
        _: &Cancellation,
        sink: &mut dyn Sink,
    ) -> Result<Completion> {
        assert_eq!(channel.run_id(), RUN);
        let root = turn.tools.iter().any(|d| d["name"] == "agent");
        let followup = turn.prompt.iter().any(|m| m["role"] == "tool");
        let has_schema = turn.tools.iter().any(|d| d["name"] == "final_output");
        let part = if root {
            assert!(!has_schema);
            if followup {
                let results = turn
                    .prompt
                    .iter()
                    .rev()
                    .find(|m| m["role"] == "tool")
                    .unwrap()["content"]
                    .clone();
                *self.results.lock().unwrap() = results.as_array().unwrap().clone();
                vec![json!({"type":"text","text":"Parent finished."})]
            } else {
                self.calls.clone()
            }
        } else {
            let user =
                turn.prompt.iter().find(|m| m["role"] == "user").unwrap()["content"][0]["text"]
                    .as_str()
                    .unwrap();
            let task=user.strip_prefix("You are the subagent \"agent\".\n\nThe caller delegated the following task to you. Complete it and return the final result directly.\n\nCaller message:\n").unwrap();
            *self
                .visits
                .lock()
                .unwrap()
                .entry(task.to_owned())
                .or_default() += 1;
            if !followup {
                assert_eq!(
                    turn.prompt.iter().filter(|m| m["role"] == "user").count(),
                    1
                );
                assert!(!turn.prompt.iter().any(|m| m["role"] == "assistant"));
            }
            if task.starts_with("parallel ") {
                self.together.wait().await;
            }
            sink.emit(Delta::Text {
                id: "child-private".into(),
                text: "private stream marker".into(),
            })
            .await?;
            match task {
                "parallel typed" => {
                    assert!(has_schema);
                    vec![call("final_output", Value::Null)]
                }
                "read team" if !followup => vec![call("list_teams", json!({}))],
                "write team" if !followup => vec![call(
                    "update_team",
                    json!({"slug":"forge","settings":{"description":"Child edit"}}),
                )],
                "must not run" => panic!("zero token share executed a model"),
                _ => vec![json!({"type":"text","text":format!("{task} finished")})],
            }
        };
        let finish = if part.iter().any(|p| p["type"] == "tool-call") {
            Finish::ToolCalls
        } else {
            Finish::Stop
        };
        Ok(Completion {
            content: part,
            finish,
            usage: json!({"inputTokens":7,"outputTokens":3,"cacheReadTokens":2,"cacheWriteTokens":1}),
        })
    }
}

#[derive(Default)]
struct Effects {
    calls: Mutex<Vec<String>>,
}
#[async_trait]
impl Capabilities for Effects {
    async fn call(&self, channel: &Channel, request: Request) -> Result<Value> {
        assert_eq!(channel.run_id(), RUN);
        self.calls.lock().unwrap().push(request.id.clone());
        match request.id.as_str() {
            "teams.list" => Ok(json!({"items":[],"nextCursor":null})),
            "teams.update" => Ok(
                json!({"id":RUN,"name":"Forge","slug":"forge","identifier":"FOR","timezone":"UTC","description":"Child edit"}),
            ),
            _ => panic!("unexpected child callback"),
        }
    }
}
fn family_engine(model: Arc<Family>) -> (Engine, Arc<Effects>) {
    let effects = Arc::new(Effects::default());
    (
        Engine::new(
            model,
            Arc::new(Executor {
                capabilities: effects.clone(),
                sandbox: None,
                features: Features::default(),
            }),
        ),
        effects,
    )
}

#[tokio::test]
async fn siblings_run_concurrently_and_fold_ordered_text_and_arbitrary_json_with_only_root_accounting()
 {
    let channel = make_channel("user");
    let mut state = initial(&channel);
    let journal = Memory::new(state.clone());
    let model = Family::new(vec![
        delegate("one", "parallel plain", None),
        delegate("two", "parallel typed", Some(json!({"type":"null"}))),
    ]);
    let (engine, _) = family_engine(model.clone());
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
        Phase::Complete
    );
    let results = model.results.lock().unwrap().clone();
    assert_eq!(results[0]["toolCallId"], "one");
    assert_eq!(
        results[0]["output"],
        json!({"type":"text","value":"parallel plain finished"})
    );
    assert_eq!(results[1]["toolCallId"], "two");
    assert_eq!(results[1]["output"], json!({"type":"json","value":null}));
    assert_eq!(state.usage(), (28, 12));
    assert_eq!(journal.load(&channel).usage(), (28, 12));
    let public = journal.normalized();
    assert!(
        !serde_json::to_string(&public)
            .unwrap()
            .contains("private stream marker")
    );
    let usage = public
        .iter()
        .filter(|e| e["type"] == "run.usage")
        .map(|e| &e["payload"]);
    assert_eq!(
        usage
            .clone()
            .map(|u| u["cachedInputTokens"].as_u64().unwrap())
            .sum::<u64>(),
        8
    );
    assert_eq!(
        usage
            .map(|u| u["cacheWriteTokens"].as_u64().unwrap())
            .sum::<u64>(),
        4
    );
}

#[tokio::test]
async fn actual_child_callbacks_and_missing_structured_outputs_reach_the_root() {
    let channel = make_channel("user");
    let mut state = initial(&channel);
    let journal = Memory::new(state.clone());
    let model = Family::new(vec![
        delegate("first", "read team", None),
        delegate("second", "missing", Some(json!({"type":"object"}))),
    ]);
    let (engine, effects) = family_engine(model.clone());
    engine
        .drive(
            &channel,
            &mut state,
            &journal,
            &Cancellation::default(),
            deadline(),
        )
        .await
        .unwrap();
    assert_eq!(*effects.calls.lock().unwrap(), ["teams.list"]);
    let results = model.results.lock().unwrap();
    assert_eq!(results[0]["output"]["value"], "read team finished");
    assert_eq!(
        results[1]["output"],
        json!({"type":"error-text","value":"The agent could not produce a result matching the requested schema."})
    );
}

#[tokio::test]
async fn zero_fanout_share_finishes_as_a_task_error_without_model_work() {
    let channel = make_channel("user");
    let mut state = initial(&channel);
    let journal = Memory::new(state.clone());
    let model = Family::new(vec![
        delegate("one", "must not run", None),
        delegate("two", "must not run", None),
    ]);
    let (mut engine, _) = family_engine(model.clone());
    engine.max_input_tokens = 8;
    engine
        .drive(
            &channel,
            &mut state,
            &journal,
            &Cancellation::default(),
            deadline(),
        )
        .await
        .unwrap();
    assert_eq!(model.count("must not run"), 0);
    for result in model.results.lock().unwrap().iter() {
        assert_eq!(
            result["output"],
            json!({"type":"error-text","value":"The session reached its configured input token limit."})
        );
    }
    assert_eq!(model.results.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn completed_sibling_usage_and_results_survive_child_approval_park_and_restore() {
    for decision in [Decision::Approved, Decision::Denied] {
        let channel = make_channel("user");
        let mut state = initial(&channel);
        let journal = Memory::new(state.clone());
        let model = Family::new(vec![
            delegate("plain", "plain", None),
            delegate("writer", "write team", None),
        ]);
        let (engine, effects) = family_engine(model.clone());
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
        assert_eq!(state.usage(), (21, 9));
        assert!(effects.calls.lock().unwrap().is_empty());
        let requests = state.pending_requests();
        assert_eq!(requests.len(), 1);
        let request = requests[0]["requestId"].as_str().unwrap();
        assert!(state.issued_request(request).is_some());
        state = journal.load(&channel);
        engine
            .resume(&channel, &mut state, &journal, request, decision)
            .await
            .unwrap();
        engine
            .drive(
                &channel,
                &mut state,
                &journal,
                &Cancellation::default(),
                deadline(),
            )
            .await
            .unwrap();
        assert_eq!(state.phase(), Phase::Complete);
        assert_eq!(model.count("plain"), 1);
        assert_eq!(
            effects.calls.lock().unwrap().len(),
            usize::from(decision == Decision::Approved)
        );
        assert_eq!(state.usage(), (35, 15));
    }
}

struct LostChildAck {
    memory: Memory,
    lost: std::sync::atomic::AtomicBool,
}
#[async_trait]
impl Journal for LostChildAck {
    async fn guard(&self, revision: u64) -> Result<()> {
        self.memory.guard(revision).await
    }
    async fn append(&self, revision: u64, event: Value) -> Result<()> {
        self.memory.append(revision, event).await
    }
    async fn commit(&self, expected: u64, next: &State, events: &[Value]) -> Result<()> {
        self.memory.commit(expected, next, events).await?;
        if next.snapshot()["children"]["slots"]
            .as_array()
            .is_some_and(|s| s.iter().any(|slot| slot["output"].is_object()))
            && !self.lost.swap(true, Ordering::SeqCst)
        {
            return Err(Error("Lost child checkpoint acknowledgement."));
        }
        Ok(())
    }
}
#[tokio::test]
async fn a_committed_child_is_not_restarted_after_ack_loss_or_billed_twice() {
    let channel = make_channel("user");
    let mut state = initial(&channel);
    let journal = LostChildAck {
        memory: Memory::new(state.clone()),
        lost: false.into(),
    };
    let model = Family::new(vec![
        delegate("once", "read team", None),
        delegate("other", "plain", None),
    ]);
    let (engine, effects) = family_engine(model.clone());
    assert!(
        engine
            .drive(
                &channel,
                &mut state,
                &journal,
                &Cancellation::default(),
                deadline()
            )
            .await
            .is_err()
    );
    state = journal.memory.load(&channel);
    let snapshot = state.snapshot();
    let settled = snapshot["children"]["slots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["output"].is_object())
        .unwrap();
    let task = if settled["call_id"] == "once" {
        "read team"
    } else {
        "plain"
    };
    let already = model.count(task);
    engine
        .drive(
            &channel,
            &mut state,
            &journal,
            &Cancellation::default(),
            deadline(),
        )
        .await
        .unwrap();
    assert_eq!(model.count(task), already);
    assert_eq!(*effects.calls.lock().unwrap(), ["teams.list"]);
    assert_eq!(state.usage(), (35, 15));
}
