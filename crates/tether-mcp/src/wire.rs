//! What goes over the pipe: one question in one line, one answer in one line, both JSON.
//! Then the go-between closes the connection.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

/// Longest question. The longest honest one holds a path of 1,000 characters.
pub const MAX_ASK: usize = 16 * 1024;
/// Longest answer: 400 apps, or a long text.
pub const MAX_ANSWER: usize = 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "ask", rename_all = "snake_case", deny_unknown_fields)]
pub enum Ask {
    /// Which tools there are now.
    Tools,
    Call {
        name: String,
        #[serde(default)]
        values: Map<String, Json>,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Answer {
    Tools {
        tools: Vec<Json>,
        /// The name of the Windows event that is set when the list has changed.
        news: Option<String>,
    },
    Done {
        value: Json,
    },
    /// Not done, and why, in words for Claude and the person.
    Refused {
        words: String,
    },
    /// There is no such tool.
    Unknown,
}

impl Answer {
    pub fn refused(words: impl Into<String>) -> Self {
        Answer::Refused { words: words.into() }
    }

    /// In one line, and never longer than the other end takes.
    pub fn line(&self) -> String {
        let text = serde_json::to_string(self).unwrap_or_default();
        if text.is_empty() || text.len() >= MAX_ANSWER {
            return r#"{"answer":"refused","words":"The answer is too long."}"#.into();
        }
        text
    }
}
