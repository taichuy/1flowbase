use super::*;

#[test]
fn indexed_calls_preserve_first_registration_and_call_order_across_rounds() {
    let calls = [
        json!({"name":"a"}),
        json!({"function":{"name":"b"}}),
        json!({"name":"a","function":{"name":"b"}}),
        json!({"name":"b","namespace":null}),
        json!({"name":"unknown"}),
        json!({"name":null,"function":{"name":"a"}}),
        json!({"name":"a"}),
    ];
    for names in [&[][..], &["a"], &["b", "a", "b"]] {
        let registrations: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(i, name)| RuntimeInternalToolRegistration {
                provider_name: name.to_string(),
                registration_id: i.to_string(),
                provider_tool: Value::Null,
                owner: Value::Null,
            })
            .collect();
        let expected: Vec<_> = calls
            .iter()
            .filter_map(|call| {
                if call.get("namespace").is_some() {
                    return None;
                }
                let name = call
                    .get("name")
                    .unwrap_or(&call["function"]["name"])
                    .as_str()?;
                registrations
                    .iter()
                    .find(|r| r.provider_name == name)
                    .map(|r| (call, r))
            })
            .collect();
        let index = registration_index(&registrations);
        for split in 0..=calls.len() {
            let actual: Vec<_> = [&calls[..split], &calls[split..]]
                .into_iter()
                .flat_map(|round| match_internal_calls(round, &index))
                .collect();
            assert_eq!(actual, expected);
        }
    }
}
