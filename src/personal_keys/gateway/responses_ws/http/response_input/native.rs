//! Lower client-side Responses tools before constructing an upstream Messages request.
use super::*;

impl ToolNames {
    pub(super) fn qualify(&self, item: &mut Value) {
        let (Some(ns), Some(name)) = (item["namespace"].as_str(), item["name"].as_str()) else {
            return;
        };
        let (ns, name) = (ns.trim(), name.trim());
        let flat = tools::flatten(ns, name);
        if self
            .namespaces
            .get(&flat)
            .is_some_and(|(decl_ns, decl_name)| decl_ns == ns && decl_name == name)
        {
            item["name"] = flat.into();
            item.as_object_mut().unwrap().remove("namespace");
        }
    }

    pub(in super::super) fn adapt_native(&mut self, src: &mut Value) -> Result<()> {
        let fields = src.as_object_mut().expect("Responses request");
        let tools: Vec<_> = tools::effective(fields)
            .map(|tool| match tool.as_str() {
                Some(name) => json!({"type":"custom","name":name}),
                None => tool.clone(),
            })
            .collect();
        if let Some(items) = fields.get_mut("input").and_then(Value::as_array_mut) {
            items.retain(|i| i["type"] != "additional_tools");
        }
        if !tools.is_empty() {
            fields.insert("tools".into(), tools.into());
        }
        self.lower_declarations(fields)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discoveries_and_tool_history_become_paired_messages_blocks() {
        let mut src = json!({"model":"test","input":[
            {"role":"user","content":"catalog"},
            {"type":"tool_search_call","call_id":"call_find","arguments":{"query":"write"}},
            {"type":"tool_search_output","call_id":"call_find","status":"completed","output":{"found":1},"tools":[{"type":"custom","name":"write"}]},
            {"type":"custom_tool_call","call_id":"call_write","name":"write","input":"Paris"},
            {"type":"custom_tool_call_output","call_id":"call_write","output":"ok"},
            {"type":"additional_tools","tools":[{"type":"tool_search"}]}],
            "tool_choice":{"type":"custom","name":"write"}});
        let mut names = ToolNames::default();
        names.adapt_native(&mut src).ok().unwrap();
        let wire = super::super::super::anthropic_chat::request(&src)
            .ok()
            .unwrap();
        assert_eq!(wire["tools"][1]["name"], "write");
        assert_eq!(wire["tool_choice"], json!({"type":"tool","name":"write"}));
        let turns = wire["messages"].as_array().unwrap();
        assert_eq!(turns.len(), 5);
        assert_eq!(turns[1]["content"][0]["input"], json!({"query":"write"}));
        assert_eq!(turns[2]["content"][0]["content"], r#"{"found":1}"#);
        assert_eq!(turns[3]["content"][0]["input"], json!({"input":"Paris"}));
        assert_eq!(turns[4]["content"][0]["tool_use_id"], "call_write");
    }
}
