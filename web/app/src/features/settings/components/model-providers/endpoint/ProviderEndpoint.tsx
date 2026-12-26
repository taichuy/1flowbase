import { Flex, Form, Input, Switch } from 'antd';
import { i18nText } from '../../../../../shared/i18n/text';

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

type Props = {
  label: string;
  protocol: string;
  required: boolean;
  defaultUrl?: string | null;
  placeholder?: string | null;
  normalizeChatPath?: boolean;
};
export function ProviderEndpoint({
  label,
  protocol,
  required,
  defaultUrl,
  placeholder,
  normalizeChatPath
}: Props) {
  const form = Form.useFormInstance();
  const full = Form.useWatch(['config', 'full_url'], form) === true;
  const value = Form.useWatch(['config', 'base_url'], form) as
    | string
    | undefined;
  const apiProtocol = Form.useWatch(['config', 'api_protocol'], form);
  const apiVersion = Form.useWatch(['config', 'api_version'], {
    form,
    preserve: true
  });
  const raw = value?.trim() || (!full && !required ? defaultUrl : '');
  const preview = raw
    ? previewEndpoint(
        raw,
        protocol,
        full,
        apiProtocol,
        apiVersion,
        normalizeChatPath
      )
    : undefined;
  const switchLabel = i18nText('settings', 'auto.full_url');
  const invalid = i18nText('settings', 'auto.invalid_endpoint');
  return (
    <Form.Item
      label={label}
      required={required || full}
      htmlFor="provider-base-url"
      extra={
        preview ? (
          <div
            className="model-provider-drawer__endpoint-preview"
            aria-live="polite"
          >
            <code>{preview}</code>
          </div>
        ) : undefined
      }
    >
      <Flex align="center" gap="small">
        <Form.Item
          name={['config', 'base_url']}
          noStyle
          dependencies={[['config', 'full_url']]}
          rules={[
            {
              required: required || full,
              whitespace: true,
              message: i18nText('settings', 'auto.please_fill_in', {
                value1: label
              })
            },
            {
              validator: (_, v) =>
                v?.trim() && previewEndpoint(v, protocol, true) === null
                  ? Promise.reject(new Error(invalid))
                  : Promise.resolve()
            }
          ]}
        >
          <Input
            id="provider-base-url"
            aria-label={label}
            placeholder={
              full ? undefined : (placeholder ?? defaultUrl ?? undefined)
            }
          />
        </Form.Item>
        <span className="model-provider-drawer__endpoint-switch">
          {switchLabel}
        </span>
        <Form.Item
          name={['config', 'full_url']}
          valuePropName="checked"
          noStyle
        >
          <Switch size="small" aria-label={switchLabel} />
        </Form.Item>
      </Flex>
    </Form.Item>
  );
}
