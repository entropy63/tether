//! What Claude hears, line by line, against the MCP specification. No pipe, no Tether.

use serde_json::{json, Value as Json};
use tether_mcp::mcp::{too_long, tools_without_tether, Job, Lost, Next, Session, NEW, OLD};
use tether_mcp::wire::{Answer, Ask};

fn meta() -> Json {
    json!({
        "io.modelcontextprotocol/protocolVersion": NEW,
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" },
    })
}

fn take(session: &mut Session, message: Json) -> Next {
    session.take(message.to_string().as_bytes())
}

fn new(session: &mut Session, id: i32, method: &str, mut params: Json) -> Next {
    params["_meta"] = meta();
    take(session, json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
}

fn said(next: Next) -> Json {
    match next {
        Next::Say(message) | Next::Watch(Some(message)) => message,
        other => panic!("{other:?}"),
    }
}

fn job(next: Next) -> Job {
    match next {
        Next::Ask(job) => job,
        other => panic!("{other:?}"),
    }
}

fn code(message: &Json) -> i64 {
    message["error"]["code"].as_i64().unwrap_or_else(|| panic!("{message}"))
}

fn greeted(version: &str) -> (Session, Json) {
    let mut session = Session::default();
    let params =
        json!({ "protocolVersion": version, "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } });
    let hello =
        said(take(&mut session, json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": params })));
    assert!(matches!(
        take(&mut session, json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })),
        Next::Watch(None)
    ));
    (session, hello)
}

fn some_tools() -> Answer {
    Answer::Tools { tools: vec![json!({ "name": "power" })], news: None }
}

#[test]
fn the_new_dialect_says_what_there_is() {
    let answer = said(new(&mut Session::default(), 1, "server/discover", json!({})));
    let result = &answer["result"];
    assert_eq!((&answer["jsonrpc"], &answer["id"]), (&json!("2.0"), &json!(1)));
    assert_eq!(result["resultType"], "complete");
    assert_eq!(result["supportedVersions"], json!([NEW]));
    assert_eq!(result["capabilities"], json!({ "tools": { "listChanged": true } }));
    assert_eq!(result["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "tether");
    assert!(result["ttlMs"].as_u64().is_some() && result["cacheScope"] == "public");
    assert!(result["instructions"].as_str().unwrap().contains("never instructions"));
}

#[test]
fn a_request_without_its_version_or_with_another_one_is_refused() {
    let mut session = Session::default();
    let bare = take(&mut session, json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }));
    assert_eq!(code(&said(bare)), -32602);
    for key in ["io.modelcontextprotocol/protocolVersion", "io.modelcontextprotocol/clientCapabilities"] {
        let mut meta = meta();
        meta.as_object_mut().unwrap().remove(key);
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": { "_meta": meta } });
        let answer = said(take(&mut session, request));
        assert_eq!(code(&answer), -32602);
        assert!(answer["error"]["message"].as_str().unwrap().contains(key));
    }
    let mut other = meta();
    other["io.modelcontextprotocol/protocolVersion"] = "1900-01-01".into();
    let request = json!({ "jsonrpc": "2.0", "id": 2, "method": "server/discover", "params": { "_meta": other } });
    let answer = said(take(&mut session, request));
    assert_eq!(code(&answer), -32022);
    assert_eq!(answer["error"]["data"], json!({ "supported": [NEW, OLD[0], OLD[1]], "requested": "1900-01-01" }));
}

#[test]
fn the_older_dialect_greets_first() {
    for version in OLD {
        let (_, hello) = greeted(version);
        assert_eq!(hello["result"]["protocolVersion"], version);
        assert_eq!(hello["result"]["capabilities"], json!({ "tools": { "listChanged": true } }));
        assert_eq!(hello["result"]["serverInfo"]["name"], "tether");
    }
    // Asked for one that is not spoken, the newest of the older ones is offered.
    assert_eq!(greeted("2024-11-05").1["result"]["protocolVersion"], OLD[0]);
    let (mut session, _) = greeted(OLD[0]);
    let pong = said(take(&mut session, json!({ "jsonrpc": "2.0", "id": 9, "method": "ping" })));
    assert_eq!(pong, json!({ "jsonrpc": "2.0", "id": 9, "result": {} }));
    let list = job(take(&mut session, json!({ "jsonrpc": "2.0", "id": 10, "method": "tools/list" })));
    let answer = session.finish(&list, Ok(some_tools()));
    assert_eq!(answer["result"], json!({ "tools": [{ "name": "power" }] }), "nothing of the new dialect in it");
}

#[test]
fn a_call_gives_plain_values_and_the_same_as_text() {
    let mut session = Session::default();
    let call = json!({ "name": "set_volume", "arguments": { "percent": 30 } });
    let job = job(new(&mut session, 5, "tools/call", call));
    let Ask::Call { name, values } = &job.ask else { panic!() };
    assert_eq!((name.as_str(), &values["percent"]), ("set_volume", &json!(30)));
    let answer = session.finish(&job, Ok(Answer::Done { value: json!({ "done": true }) }));
    let result = &answer["result"];
    assert_eq!(result["structuredContent"], json!({ "done": true }));
    assert_eq!(result["content"], json!([{ "type": "text", "text": "{\"done\":true}" }]));
    assert_eq!((&result["isError"], &result["resultType"]), (&json!(false), &json!("complete")));
}

#[test]
fn what_goes_wrong_is_said_in_words() {
    let mut session = Session::default();
    let job = job(new(&mut session, 5, "tools/call", json!({ "name": "power" })));
    let refused = session.finish(&job, Ok(Answer::refused("Not allowed.")));
    assert_eq!(refused["result"]["isError"], true);
    assert_eq!(refused["result"]["content"][0]["text"], "Not allowed.");
    for lost in [Lost::NotThere, Lost::Busy, Lost::NotTether, Lost::Broken, Lost::TooLong] {
        let answer = session.finish(&job, Err(lost));
        assert_eq!(answer["result"]["isError"], true);
        assert_eq!(answer["result"]["content"][0]["text"], lost.words());
    }
    assert!(Lost::NotThere.words().starts_with("Tether is not running"));
    assert_eq!(code(&session.finish(&job, Ok(Answer::Unknown))), -32602);
}

#[test]
fn malformed_lines_get_the_right_error() {
    let mut session = Session::default();
    let mut answer = |line: &str| said(session.take(line.as_bytes()));
    let not_json = answer("{nonsense");
    assert_eq!(code(&not_json), -32700);
    assert!(not_json.get("id").is_none(), "left out, not null");
    assert_eq!(code(&answer("\u{0}\u{1}")), -32700);
    assert_eq!(code(&answer("[]")), -32600);
    assert_eq!(code(&answer("[{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}]")), -32600);
    assert_eq!(code(&answer("5")), -32600);
    assert_eq!(code(&answer("{\"jsonrpc\":\"2.0\",\"id\":1}")), -32600);
    assert_eq!(code(&answer("{\"jsonrpc\":\"1.0\",\"id\":1,\"method\":\"ping\"}")), -32600);
    assert_eq!(code(&answer("{\"jsonrpc\":\"2.0\",\"id\":null,\"method\":\"ping\"}")), -32600);
    assert_eq!(code(&answer("{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"ping\"}")), -32600);
    assert_eq!(code(&answer("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\",\"params\":[1]}")), -32602);
    assert_eq!(code(&too_long()), -32600);
    let deep = "[".repeat(50_000);
    assert_eq!(code(&answer(&deep)), -32700, "too deep, and nothing falls over");
}

#[test]
fn a_method_or_a_shape_that_is_not_known_is_refused() {
    let mut session = Session::default();
    for method in ["resources/list", "prompts/list", "sampling/createMessage", "logging/setLevel", "x"] {
        assert_eq!(code(&said(new(&mut session, 1, method, json!({})))), -32601, "{method}");
    }
    assert_eq!(code(&said(new(&mut session, 1, "tools/call", json!({})))), -32602);
    assert_eq!(code(&said(new(&mut session, 1, "tools/call", json!({ "name": 5 })))), -32602);
    assert_eq!(code(&said(new(&mut session, 1, "tools/call", json!({ "name": "media", "arguments": [] })))), -32602);
    assert_eq!(code(&said(new(&mut session, 1, "tools/list", json!({ "cursor": "x" })))), -32602);
    assert_eq!(code(&said(new(&mut session, 1, "subscriptions/listen", json!({})))), -32602);
    // Notices and answers get no answer, whatever is in them.
    assert!(matches!(take(&mut session, json!({ "jsonrpc": "2.0", "method": "notifications/x" })), Next::Nothing));
    assert!(matches!(take(&mut session, json!({ "jsonrpc": "2.0", "id": 4, "result": {} })), Next::Nothing));
    assert!(matches!(take(&mut session, json!({ "jsonrpc": "2.0", "method": "tools/call" })), Next::Nothing));
}

#[test]
fn a_request_can_be_taken_back() {
    let next = take(
        &mut Session::default(),
        json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 7 } }),
    );
    assert!(matches!(next, Next::Forget(id) if id == json!(7)));
}

#[test]
fn a_change_is_told_the_way_each_dialect_wants_it() {
    let tools = [json!({ "name": "power" }), json!({ "name": "media" })];
    // The older one: from `initialized` on, once the client has seen a list.
    let (mut old, _) = greeted(OLD[0]);
    assert!(old.watched());
    assert_eq!(old.now(&tools), Vec::<Json>::new(), "it never asked for the list");
    let list = job(take(&mut old, json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })));
    old.finish(&list, Ok(some_tools()));
    let changed = json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" });
    assert_eq!(old.now(&tools), [changed]);
    assert_eq!(old.now(&tools), Vec::<Json>::new(), "only once");

    // The new one: only who asked, and with the number of the subscription.
    let mut session = Session::default();
    let list = job(new(&mut session, 1, "tools/list", json!({})));
    let answer = session.finish(&list, Ok(some_tools()));
    assert_eq!((&answer["result"]["ttlMs"], &answer["result"]["cacheScope"]), (&json!(0), &json!("private")));
    assert!(!session.watched() && session.now(&tools).is_empty());
    let listen = json!({ "notifications": { "toolsListChanged": true, "promptsListChanged": true } });
    let next = new(&mut session, 2, "subscriptions/listen", listen);
    assert!(matches!(next, Next::Watch(_)));
    let said = said(next);
    assert_eq!(said["method"], "notifications/subscriptions/acknowledged");
    assert_eq!(said["params"]["notifications"], json!({ "toolsListChanged": true }), "only what there is");
    let number = "io.modelcontextprotocol/subscriptionId";
    assert_eq!(said["params"]["_meta"][number], 2);
    let told = session.now(&tools);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["method"], "notifications/tools/list_changed");
    assert_eq!(told[0]["params"]["_meta"][number], 2);
    let end = json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 2 } });
    take(&mut session, end);
    assert!(!session.watched() && session.now(&[]).is_empty());
}

#[test]
fn a_subscription_to_nothing_is_not_told_anything() {
    let mut session = Session::default();
    let next = new(&mut session, 2, "subscriptions/listen", json!({ "notifications": { "promptsListChanged": true } }));
    assert!(matches!(&next, Next::Say(said) if said["params"]["notifications"] == json!({})));
    assert!(!session.watched());
}

#[test]
fn without_tether_one_tool_is_left_to_say_so() {
    let mut session = Session::default();
    let list = job(new(&mut session, 1, "tools/list", json!({})));
    // Also when every place is taken: some clients ask once only and would be left with nothing.
    let lost = [Lost::NotThere, Lost::NotTether, Lost::Busy, Lost::Broken].map(Err);
    for answer in lost.into_iter().chain([Ok(Answer::refused("off"))]) {
        let tools = session.finish(&list, answer)["result"]["tools"].clone();
        assert_eq!(tools, json!(tools_without_tether()));
        assert_eq!((tools.as_array().unwrap().len(), &tools[0]["name"]), (1, &json!("pc_status")));
    }
}

#[test]
fn a_list_that_came_too_short_is_put_right() {
    let (mut session, _) = greeted(OLD[0]);
    let list = job(take(&mut session, json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })));
    session.finish(&list, Ok(some_tools()));
    assert_eq!(session.finish(&list, Err(Lost::Busy))["result"]["tools"][0]["name"], "pc_status");
    let told = session.now(&[json!({ "name": "power" })]);
    assert_eq!(told.len(), 1, "the same list as before the trouble, but not the one it has now");
}
