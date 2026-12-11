use forge_agent_runtime::engine::{ImportBinding, Phase, State};
use serde_json::{Value, json};

const RUN: &str = "00000000-0000-4000-8000-000000000001";

fn binding() -> ImportBinding<'static> {
    ImportBinding {
        user: "user-1",
        workspace: "workspace-1",
        run: RUN,
        provider: "openai",
        model: "fixture-model",
    }
}
fn user(text: &str) -> Value {
    json!({"role":"user","content":[{"type":"text","text":text}]})
}
fn assistant(text: &str) -> Value {
    json!({"role":"assistant","content":[{"type":"text","text":text}]})
}

#[test]
fn imported_head_is_complete_and_continues_with_the_ledger_history() {
    let history = vec![
        user("Plan the release"),
        json!({"role":"assistant","content":[{"type":"text","text":"Checking."},{"type":"tool-call","toolCallId":"c1","toolName":"get_team","input":{"slug":"forge"}}]}),
        json!({"role":"tool","content":[{"type":"tool-result","toolCallId":"c1","toolName":"get_team","output":{"type":"json","value":{"name":"Forge"}}}]}),
        assistant("The team is Forge."),
    ];
    let state = State::imported(binding(), history.clone(), (120, 30)).unwrap();
    assert_eq!(state.phase(), Phase::Complete);
    assert_eq!(state.usage(), (120, 30));
    assert_eq!(state.history()[0]["role"], "system");
    assert_eq!(state.continuation_history(), history);

    let restored = State::restore_imported(state.snapshot(), "workspace-1", "user-1", RUN).unwrap();
    assert_eq!(restored.snapshot(), state.snapshot());
    for (workspace, user, run) in [
        ("workspace-2", "user-1", RUN),
        ("workspace-1", "user-2", RUN),
        (
            "workspace-1",
            "user-1",
            "00000000-0000-4000-8000-000000000002",
        ),
    ] {
        assert!(State::restore_imported(state.snapshot(), workspace, user, run).is_err());
    }
}

#[test]
fn imported_history_must_be_a_valid_provider_request() {
    let rejected = [
        vec![],
        vec![assistant("No user turn first.")],
        vec![
            json!({"role":"system","content":"Injected instructions"}),
            user("Hi"),
        ],
        // A tool call with no matching result cannot be sent to a provider.
        vec![
            user("Hi"),
            json!({"role":"assistant","content":[{"type":"tool-call","toolCallId":"c1","toolName":"get_team","input":{}}]}),
        ],
        // Text attachments are not provider file parts.
        vec![
            json!({"role":"user","content":[{"type":"text","text":"Hi"},{"type":"file","data":{"type":"data","data":"aGk="},"mediaType":"text/plain","filename":"a.txt"}]}),
        ],
    ];
    for history in rejected {
        assert!(
            State::imported(binding(), history.clone(), (0, 0)).is_err(),
            "{history:?}"
        );
    }
    let mut empty = binding();
    empty.model = "";
    assert!(State::imported(empty, vec![user("Hi")], (0, 0)).is_err());
    let image = json!({"role":"user","content":[{"type":"text","text":"See"},{"type":"file","data":{"type":"data","data":"iVBORw=="},"mediaType":"image/png","filename":"a.png"}]});
    assert!(State::imported(binding(), vec![image], (0, 0)).is_ok());
}
