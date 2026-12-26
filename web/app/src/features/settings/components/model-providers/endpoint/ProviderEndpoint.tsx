import { Flex, Form, Input, Switch } from 'antd';
import { i18nText } from '../../../../../shared/i18n/text';
import { previewEndpoint } from './preview-endpoint';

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
