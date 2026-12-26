// The catalog protocol is the default. Individual requests can select another
// protocol, model or streaming action, so this is an example, not a routing rule.
export function previewEndpoint(
  raw: string,
  protocol: string,
  full: boolean,
  apiProtocol?: string,
  apiVersion?: string,
  normalizeChatPath = false
) {
  let url: URL;
  try {
    url = new URL(raw.trim());
  } catch {
    return null;
  }
  if (!['http:', 'https:'].includes(url.protocol) || raw.includes('#'))
    return null;
  if (!full) {
    let base = url.pathname.replace(/\/+$/, '');
    if (normalizeChatPath) base = base.replace(/\/+chat\/completions$/i, '');
    let path: string;
    switch (protocol) {
      case 'openai_responses':
        path = '/responses';
        break;
      case 'openai_compatible':
      case 'openai_chat':
        path = '/chat/completions';
        break;
      case 'anthropic_messages':
        path = '/v1/messages';
        break;
      case 'gemini':
        path = '/v1beta/models/{model}:streamGenerateContent';
        break;
      case 'aliyun_bailian': {
        const [prefix, action] =
          apiProtocol === 'anthropic_messages'
            ? ['/apps/anthropic', '/v1/messages']
            : apiProtocol === 'dashscope'
              ? ['/api/v1', '/services/aigc/text-generation/generation']
              : [
                  '/compatible-mode/v1',
                  apiProtocol === 'openai_responses'
                    ? '/responses'
                    : '/chat/completions'
                ];
        path = (base.endsWith(prefix) ? '' : prefix) + action;
        break;
      }
      default:
        return undefined;
    }
    url.pathname = base + path;
  }
  if (protocol === 'gemini' && !url.searchParams.has('alt'))
    url.searchParams.append('alt', 'sse');
  if (
    apiVersion?.trim() &&
    !Array.from(url.searchParams.keys()).some(
      (key) => key.toLowerCase() === 'api-version'
    )
  )
    url.searchParams.append('api-version', apiVersion.trim());
  return protocol === 'gemini' && !full
    ? url.href.replace(
        '%7Bmodel%7D:streamGenerateContent',
        '{model}:streamGenerateContent'
      )
    : url.href;
}
