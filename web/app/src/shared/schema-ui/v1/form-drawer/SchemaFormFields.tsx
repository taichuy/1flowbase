import CheckOutlined from '@ant-design/icons/es/icons/CheckOutlined';
import CopyOutlined from '@ant-design/icons/es/icons/CopyOutlined';
import {
  Button,
  Flex,
  Form,
  Input,
  Space,
  Switch,
  Typography,
  type FormInstance
} from 'antd';
import type { Rule } from 'antd/es/form';
import { useEffect, useRef, useState } from 'react';

import { i18nText } from '../../../i18n/text';
import type {
  PluginFormFieldSchema,
  PluginFormSchema
} from '../contracts/plugin-form-schema';
import type { SchemaFormValues } from './SchemaFormDrawer';
import { resolveSchemaFieldValueTemplate } from './schema-field-value-template';
import { renderSchemaFormFieldControl } from './schema-form-field-control';

function SchemaTemplateReadOnlyControl({
  field,
  form,
  initialValues,
  templateContext
}: {
  field: PluginFormFieldSchema;
  form: FormInstance<SchemaFormValues>;
  initialValues: SchemaFormValues;
  templateContext?: Record<string, string>;
}) {
  const watchedValues = Form.useWatch([], form);
  const [copied, setCopied] = useState(false);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timerRef.current !== null) {
        clearTimeout(timerRef.current);
      }
    },
    []
  );
  const effectiveValues =
    watchedValues && Object.keys(watchedValues).length > 0
      ? watchedValues
      : initialValues;
  const computedValue = resolveSchemaFieldValueTemplate(
    field.value_template ?? '',
    effectiveValues,
    templateContext
  );
  const copyLabel = copied
    ? i18nText('schemaUi', 'auto.copied_value')
    : i18nText('schemaUi', 'auto.copy_value');
  const handleCopy = async () => {
    if (!computedValue || !navigator.clipboard?.writeText) {
      return;
    }
    await navigator.clipboard.writeText(computedValue);
    setCopied(true);
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
    }
    timerRef.current = setTimeout(() => {
      setCopied(false);
      timerRef.current = null;
    }, 1500);
  };

  return (
    <Space.Compact className="schema-form-drawer__readonly-group">
      <Input
        aria-label={field.label}
        placeholder={field.placeholder}
        readOnly
        value={computedValue}
      />
      <Button
        aria-label={`${copyLabel} ${field.label}`}
        disabled={!computedValue}
        icon={copied ? <CheckOutlined /> : <CopyOutlined />}
        htmlType="button"
        onClick={() => void handleCopy()}
      >
        {copyLabel}
      </Button>
    </Space.Compact>
  );
}

function fieldRules(field: PluginFormFieldSchema): Rule[] {
  const rules: Rule[] = [];
  if (field.required) {
    rules.push({
      required: true,
      message: i18nText('schemaUi', 'auto.field_required', {
        value1: field.label
      })
    });
  }
  if (field.pattern) {
    rules.push({
      pattern: new RegExp(field.pattern),
      message: i18nText('schemaUi', 'auto.field_pattern_invalid', {
        value1: field.label
      })
    });
  }
  return rules;
}

export function SchemaFormFields({
  schema,
  form,
  initialValues,
  templateContext
}: {
  schema: PluginFormSchema;
  form: FormInstance<SchemaFormValues>;
  initialValues: SchemaFormValues;
  templateContext?: Record<string, string>;
}) {
  return schema.fields.map((field) =>
    field.type === 'boolean' && field.control === 'inline-switch' ? (
      <Form.Item extra={field.description} key={field.key}>
        <Flex
          align="center"
          className="schema-form-drawer__inline-switch"
          gap="small"
        >
          <Typography.Text>{field.label}</Typography.Text>
          <Form.Item
            noStyle
            name={field.key}
            rules={fieldRules(field)}
            valuePropName="checked"
          >
            <Switch aria-label={field.label} />
          </Form.Item>
        </Flex>
      </Form.Item>
    ) : field.read_only && field.value_template ? (
      <Form.Item extra={field.description} key={field.key} label={field.label}>
        <SchemaTemplateReadOnlyControl
          field={field}
          form={form}
          initialValues={initialValues}
          templateContext={templateContext}
        />
      </Form.Item>
    ) : (
      <Form.Item
        extra={field.description}
        key={field.key}
        label={field.label}
        name={field.key}
        rules={fieldRules(field)}
        valuePropName={field.type === 'boolean' ? 'checked' : 'value'}
      >
        {field.read_only ? (
          <Input disabled placeholder={field.placeholder} />
        ) : (
          renderSchemaFormFieldControl(field)
        )}
      </Form.Item>
    )
  );
}
