use super::*;
impl Session {
    pub fn conversations(&self, me: u64) -> Option<Vec<Conversation>> {
        let value: serde_json::Value = self
            .get(&format!("/users/{me}/conversations?limit=50"))
            .ok()?;
        Some(
            value["collection"]
                .as_array()?
                .iter()
                .take(50)
                .filter_map(|entry| {
                    let other = entry["users"]
                        .as_array()?
                        .iter()
                        .find(|user| user["id"].as_u64().is_some_and(|id| id != me))?;
                    let last = &entry["last_message"];
                    Some(Conversation {
                        other: other["id"].as_u64()?,
                        name: clean(other["username"].as_str().unwrap_or_default(), 120),
                        avatar: other["avatar_url"].as_str().and_then(artwork_url),
                        last: clean(last["content"].as_str().unwrap_or_default(), 200),
                        sent_at: clean(last["sent_at"].as_str().unwrap_or_default(), 40),
                        mine: sender_id(&last["sender"]) == Some(me)
                            || last["sender_urn"].as_str()
                                == Some(format!("soundcloud:users:{me}").as_str()),
                        read: entry["read"].as_bool().unwrap_or(true),
                    })
                })
                .collect(),
        )
    }

    pub fn messages(
        &self,
        me: u64,
        other: u64,
        offset: Option<&str>,
    ) -> Option<(Vec<Message>, Option<String>)> {
        let mut path = format!("/users/{me}/conversations/{other}/messages?limit=30");
        if let Some(offset) = offset.filter(|offset| safe_cursor(offset)) {
            path.push_str("&offset=");
            path.push_str(offset);
        }
        let value: serde_json::Value = self.get(&path).ok()?;
        let me_urn = format!("soundcloud:users:{me}");
        let mut list: Vec<Message> = value["collection"]
            .as_array()?
            .iter()
            .take(50)
            .map(|entry| Message {
                mine: sender_id(&entry["sender"]) == Some(me)
                    || entry["sender_urn"].as_str() == Some(me_urn.as_str()),
                content: clean_block(
                    entry["content"].as_str().unwrap_or_default().to_owned(),
                    4000,
                ),
                sent_at: clean(entry["sent_at"].as_str().unwrap_or_default(), 40),
            })
            .collect();
        list.sort_by(|a, b| a.sent_at.cmp(&b.sent_at));
        let next = value["next_href"]
            .as_str()
            .and_then(|href| href.split_once('?'))
            .and_then(|(_, query)| {
                query
                    .split('&')
                    .find_map(|pair| pair.strip_prefix("offset="))
                    .map(str::to_owned)
            })
            .filter(|offset| safe_cursor(offset));
        Some((list, next))
    }

    pub fn block_action(&self, user: u64, on: bool) -> Result<Action, ApiError> {
        let path = format!("/me/mutings/soundcloud:users:{user}");
        self.action(if on { "PUT" } else { "DELETE" }, &path, None)
    }

    pub fn blocked(&self) -> Option<HashSet<u64>> {
        let value: serde_json::Value = self.get("/me/mutings/users/ids?limit=5000").ok()?;
        let list = value.get("collection").unwrap_or(&value).as_array()?;
        Some(
            list.iter()
                .take(10_000)
                .filter_map(serde_json::Value::as_u64)
                .collect(),
        )
    }

    pub fn delete_conversation_action(&self, me: u64, other: u64) -> Result<Action, ApiError> {
        self.action(
            "DELETE",
            &format!("/users/{me}/conversations/{other}"),
            None,
        )
    }

    pub fn read_conversation_action(&self, me: u64, other: u64) -> Result<Action, ApiError> {
        let mut action = self.action(
            "PUT",
            &format!("/users/{me}/conversations/{other}"),
            Some("read=true".to_owned()),
        )?;
        action.form = true;
        Ok(action)
    }

    pub fn send_message_action(&self, me: u64, other: u64, text: &str) -> Result<Action, ApiError> {
        let text: String = text.chars().take(4000).collect();
        if text.trim().is_empty() {
            return Err(ApiError::Format);
        }
        let body = serde_json::json!({ "contents": text }).to_string();
        self.action(
            "POST",
            &format!("/users/{me}/conversations/{other}"),
            Some(body),
        )
    }
}
