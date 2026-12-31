//! Private client vocabulary stops here. These headers never grant identity or authority.
use super::super::protocol_translation::TranslationProtocol;

pub const SESSION: &str = "x-1flowbase-client-session";
pub const THREAD: &str = "x-1flowbase-client-thread";

// @field-contract-compat source=x-1flowbase-client-session alias=x-claude-code-session-id remove_by=2027-06-30
pub const MESSAGES_SESSION: &str = "x-claude-code-session-id";
// @field-contract-compat source=x-1flowbase-client-session alias=x-deepseek-harness-session-id remove_by=2027-06-30
const HARNESS_SESSION: &str = "x-deepseek-harness-session-id";
// @field-contract-compat source=x-1flowbase-client-session alias=x-opencode-session remove_by=2027-06-30
const CODE_SESSION: &str = "x-opencode-session";
// @field-contract-compat source=x-1flowbase-client-session alias=x-session-id remove_by=2027-06-30
const SESSION_ID: &str = "x-session-id";
// @field-contract-compat source=x-1flowbase-client-session alias=session-id remove_by=2027-06-30
pub const CHAT_SESSION: &str = "session-id";
// @field-contract-compat source=x-1flowbase-client-thread alias=thread-id remove_by=2027-06-30
pub const THREAD_ID: &str = "thread-id";
// @field-contract-compat source=request_kind alias=x-deepseek-harness-compact remove_by=2027-06-30
pub(crate) const COMPACT: &str = "x-deepseek-harness-compact";
// @field-contract-compat source=subagent_kind alias=x-openai-subagent remove_by=2027-06-30
pub(crate) const SUBAGENT: &str = "x-openai-subagent";
// @field-contract-compat source=parent_thread_id alias=x-codex-parent-thread-id remove_by=2027-06-30
pub(crate) const PARENT: &str = "x-codex-parent-thread-id";
// @field-contract-compat source=client_metadata alias=x-codex-turn-metadata remove_by=2027-06-30
pub const TURN: &str = "x-codex-turn-metadata";

pub(crate) fn session_names(protocol: TranslationProtocol) -> &'static [&'static str] {
    match protocol {
        TranslationProtocol::AnthropicMessages => &[
            SESSION,
            MESSAGES_SESSION,
            HARNESS_SESSION,
            CODE_SESSION,
            SESSION_ID,
        ],
        TranslationProtocol::OpenAiChat => &[
            SESSION,
            HARNESS_SESSION,
            CODE_SESSION,
            SESSION_ID,
            CHAT_SESSION,
        ],
        // Responses rewrites session-id into a reconnect key, not a client declaration.
        TranslationProtocol::OpenAiResponses => &[SESSION],
        TranslationProtocol::Native => &[],
    }
}

pub(crate) fn thread_names(protocol: TranslationProtocol) -> &'static [&'static str] {
    match protocol {
        TranslationProtocol::OpenAiChat | TranslationProtocol::OpenAiResponses => {
            &[THREAD, THREAD_ID]
        }
        TranslationProtocol::AnthropicMessages => &[THREAD],
        TranslationProtocol::Native => &[],
    }
}
