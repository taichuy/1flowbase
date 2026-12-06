import CheckOutlined from '@ant-design/icons/es/icons/CheckOutlined';
import CopyOutlined from '@ant-design/icons/es/icons/CopyOutlined';
import {
  Alert,
  Button,
  Drawer,
  Flex,
  Form,
  type FormInstance,
  Input,
  Modal,
  Space,
  Switch,
  Typography
} from 'antd';
import { useTranslation } from 'react-i18next';
import type { Rule } from 'antd/es/form';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode
} from 'react';

import { i18nText } from '../../../i18n/text';
import { ResizableDrawer } from '../../../ui/resizable-drawer/ResizableDrawer';
import type {
  PluginFormFieldSchema,
  PluginFormSchema,
  PluginFormValue
} from '../contracts/plugin-form-schema';

import { renderSchemaFormFieldControl } from './schema-form-field-control';

import './schema-form-drawer.css';

export type SchemaFormValues = Record<string, PluginFormValue | undefined>;

export interface SchemaFormDrawerContext {
  validate: () => Promise<boolean>;
  submit: () => Promise<void>;
  reset: () => void;
  close: () => void;
  getValues: () => SchemaFormValues;
  setValues: (values: SchemaFormValues) => void;
  setFieldValue: (name: string, value: PluginFormValue | undefined) => void;
}

export interface SchemaFormDrawerAction {
  key: string;
  label: string;
  icon?: ReactNode;
  placement?: 'left' | 'right';
  variant?: 'default' | 'danger';
  disabled?: boolean;
  loading?: boolean;
  onClick: (context: SchemaFormDrawerContext) => Promise<void> | void;
}

export interface SchemaFormDrawerStatusMessage {
  key: string;
  message: ReactNode;
  type: 'error' | 'info' | 'success' | 'warning';
}

export interface SchemaFormDrawerProps {
  open: boolean;
  actionsPlacement?: 'footer' | 'header';
  title: string;
  subtitle?: string;
  schema: PluginFormSchema;
  initialValues?: SchemaFormValues;
  bodyClassName?: string;
  defaultWidth?: number;
  disabled?: boolean;
  leadingContent?: ReactNode;
  maxWidth?: number;
  minWidth?: number;
  resizable?: boolean;
  resizeLabel?: string;
  rootClassName?: string;
  statusMessages?: SchemaFormDrawerStatusMessage[];
  submitDisabled?: boolean;
  submitting?: boolean;
  submitText?: string;
  cancelText?: string;
  templateContext?: Record<string, string>;
  trailingContent?: ReactNode;
  width?: number | string;
  onSubmit: (
    values: SchemaFormValues,
    context: SchemaFormDrawerContext
  ) => Promise<unknown> | unknown;
  onBeforeSubmit?: (
    values: SchemaFormValues,
    context: SchemaFormDrawerContext
  ) => Promise<boolean | void> | boolean | void;
  onSubmitSuccess?: (result: unknown, context: SchemaFormDrawerContext) => void;
  onSubmitError?: (error: unknown, context: SchemaFormDrawerContext) => void;
  onCancel?: (context: SchemaFormDrawerContext) => void;
  onValuesChange?: (
    values: SchemaFormValues,
    changed: SchemaFormValues,
    context: SchemaFormDrawerContext
  ) => void;
  extra?: ReactNode;
  extraActions?: SchemaFormDrawerAction[];
  footerAlign?: 'start' | 'end';
}

const EMPTY_EXTRA_ACTIONS: SchemaFormDrawerAction[] = [];
const EMPTY_STATUS_MESSAGES: SchemaFormDrawerStatusMessage[] = [];

const DEFAULT_SCHEMA_FORM_DRAWER_WIDTH = 560;
const DEFAULT_SCHEMA_FORM_DRAWER_MIN_WIDTH = 360;
const DEFAULT_SCHEMA_FORM_DRAWER_MAX_WIDTH = 960;

function defaultValuesFromSchema(schema: PluginFormSchema): SchemaFormValues {
  return Object.fromEntries(
    schema.fields
      .filter(
        (field) =>
          !(field.read_only && field.value_template) &&
          field.default_value !== undefined
      )
      .map((field) => [field.key, field.default_value])
  );
}

export function resolveSchemaFieldValueTemplate(
  template: string,
  values: SchemaFormValues | undefined,
  context?: Record<string, string>
): string {
  let missing = false;
  const rendered = template.replace(
    /\{\{\s*([a-zA-Z0-9_.-]+)\s*\}\}(\/?)/gu,
    (_match, key: string, trailingSlash: string) => {
      const rawFromForm = values?.[key];
      const raw =
        typeof rawFromForm === 'string' ||
        typeof rawFromForm === 'number' ||
        typeof rawFromForm === 'boolean'
          ? String(rawFromForm).trim()
          : (context?.[key]?.trim() ?? '');
      if (!raw) {
        missing = true;
        return '';
      }
      return trailingSlash ? `${raw.replace(/\/+$/u, '')}/` : raw;
    }
  );
  return missing ? '' : rendered;
}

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

function drawerTitle(title: string, subtitle?: string) {
  if (!subtitle) {
    return title;
  }

  return (
    <Space
      className="schema-form-drawer__title"
      orientation="vertical"
      size={0}
    >
      <span>{title}</span>
      <span className="schema-form-drawer__subtitle">{subtitle}</span>
    </Space>
  );
}

function errorMessageFrom(error: unknown) {
  if (error instanceof Error && error.message.trim().length > 0) {
    return error.message;
  }
  if (typeof error === 'string' && error.trim().length > 0) {
    return error;
  }
  return i18nText('schemaUi', 'auto.submit_failed');
}

export function SchemaFormDrawer({
  actionsPlacement = 'footer',
  bodyClassName,
  cancelText,
  defaultWidth,
  disabled = false,
  extra,
  extraActions = EMPTY_EXTRA_ACTIONS,
  footerAlign = 'start',
  initialValues,
  leadingContent,
  maxWidth = DEFAULT_SCHEMA_FORM_DRAWER_MAX_WIDTH,
  minWidth = DEFAULT_SCHEMA_FORM_DRAWER_MIN_WIDTH,
  onBeforeSubmit,
  onCancel,
  onSubmit,
  onSubmitError,
  onSubmitSuccess,
  onValuesChange,
  open,
  resizable = false,
  resizeLabel,
  rootClassName,
  schema,
  statusMessages = EMPTY_STATUS_MESSAGES,
  submitDisabled = false,
  submitText,
  submitting,
  subtitle,
  templateContext,
  title,
  trailingContent,
  width = DEFAULT_SCHEMA_FORM_DRAWER_WIDTH
}: SchemaFormDrawerProps) {
  const { t } = useTranslation('schemaUi');
  const [form] = Form.useForm<SchemaFormValues>();
  const [localSubmitting, setLocalSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const contextRef = useRef<SchemaFormDrawerContext | null>(null);
  const initialResizableWidth =
    defaultWidth ??
    (typeof width === 'number' ? width : DEFAULT_SCHEMA_FORM_DRAWER_WIDTH);
  const isSubmitting = submitting ?? localSubmitting;
  const resolvedSubmitText = submitText ?? i18nText('schemaUi', 'auto.save');
  const resolvedCancelText = cancelText ?? i18nText('schemaUi', 'auto.cancel');
  const resolvedInitialValues = useMemo(
    () => {
      // A complete record already owns every field's initial value. Rebuilding
      // its translated schema must not manufacture a new record/reset the draft.
      if (
        initialValues &&
        schema.fields.every(
          ({ key, read_only, value_template }) =>
            (Boolean(read_only) && Boolean(value_template)) ||
            Object.hasOwn(initialValues, key)
        )
      ) {
        return initialValues;
      }
      return { ...defaultValuesFromSchema(schema), ...initialValues };
    },
    [initialValues, schema]
  );

  const getValues = useCallback(
    () => form.getFieldsValue(true) as SchemaFormValues,
    [form]
  );

  const validate = useCallback(async () => {
    try {
      await form.validateFields();
      return true;
    } catch {
      return false;
    }
  }, [form]);

  const currentContext = useCallback(() => {
    if (!contextRef.current) {
      throw new Error('SchemaFormDrawer context is not ready');
    }
    return contextRef.current;
  }, []);

  const closeWithoutSubmit = useCallback(() => {
    onCancel?.(currentContext());
  }, [currentContext, onCancel]);

  const confirmClose = useCallback(() => {
    if (!form.isFieldsTouched()) {
      closeWithoutSubmit();
      return;
    }

    Modal.confirm({
      title: i18nText('schemaUi', 'auto.discard_unsaved_changes_title'),
      content: i18nText('schemaUi', 'auto.discard_unsaved_changes_content'),
      okText: i18nText('schemaUi', 'auto.discard_changes'),
      cancelText: i18nText('schemaUi', 'auto.keep_editing'),
      onOk: closeWithoutSubmit
    });
  }, [closeWithoutSubmit, form]);

  const submitForm = useCallback(async () => {
    setSubmitError(null);
    let values: SchemaFormValues;
    try {
      values = (await form.validateFields()) as SchemaFormValues;
    } catch {
      return;
    }
    const context = currentContext();
    const shouldContinue = await onBeforeSubmit?.(values, context);
    if (shouldContinue === false) {
      return;
    }

    setLocalSubmitting(true);
    try {
      const result = await onSubmit(values, context);
      onSubmitSuccess?.(result, context);
    } catch (error) {
      setSubmitError(errorMessageFrom(error));
      onSubmitError?.(error, context);
    } finally {
      setLocalSubmitting(false);
    }
  }, [
    currentContext,
    form,
    onBeforeSubmit,
    onSubmit,
    onSubmitError,
    onSubmitSuccess
  ]);

  const context = useMemo<SchemaFormDrawerContext>(
    () => ({
      close: confirmClose,
      getValues,
      reset: () => {
        form.resetFields();
        setSubmitError(null);
      },
      setFieldValue: (name, value) => form.setFieldValue(name, value),
      setValues: (values) => form.setFieldsValue(values),
      submit: submitForm,
      validate
    }),
    [confirmClose, form, getValues, submitForm, validate]
  );
  contextRef.current = context;

  useEffect(() => {
    if (!open) {
      return;
    }
    // setFieldsValue merges: clear omitted values when the owner switches records
    // without resetFields, which would remount custom field controls.
    const clearedValues = Object.fromEntries(
      Object.keys(form.getFieldsValue(true)).map((key) => [key, undefined])
    );
    // Clear first: Antd also deep-merges object values, so combining the
    // clearing patch with the new record would retain omitted nested keys.
    form.setFieldsValue(clearedValues);
    form.setFieldsValue(resolvedInitialValues);
    setSubmitError(null);
  }, [form, open, resolvedInitialValues]);

  const leftActions = extraActions.filter(
    (action) => action.placement === 'left'
  );
  const rightActions = extraActions.filter(
    (action) => action.placement !== 'left'
  );

  const footer = (
    <Flex
      className={`schema-form-drawer__footer${footerAlign === 'end' ? ' schema-form-drawer__footer--end' : ''}`}
      gap="small"
      justify={leftActions.length > 0 ? 'space-between' : footerAlign}
      wrap
    >
      <Space wrap>
        {leftActions.map((action) => (
          <Button
            danger={action.variant === 'danger'}
            disabled={disabled || action.disabled || isSubmitting}
            icon={action.icon}
            key={action.key}
            loading={action.loading}
            onClick={() => void action.onClick(context)}
          >
            {action.label}
          </Button>
        ))}
      </Space>
      <Space wrap>
        {rightActions.map((action) => (
          <Button
            danger={action.variant === 'danger'}
            disabled={disabled || action.disabled || isSubmitting}
            icon={action.icon}
            key={action.key}
            loading={action.loading}
            onClick={() => void action.onClick(context)}
          >
            {action.label}
          </Button>
        ))}
        {footerAlign === 'end' && (
          <Button
            className="schema-form-drawer__cancel"
            aria-label={resolvedCancelText}
            disabled={isSubmitting}
            onClick={confirmClose}
          >
            {resolvedCancelText}
          </Button>
        )}
        <Button
          className="schema-form-drawer__submit"
          aria-label={resolvedSubmitText}
          disabled={disabled || submitDisabled}
          loading={isSubmitting}
          type="primary"
          onClick={() => void submitForm()}
        >
          {resolvedSubmitText}
        </Button>
        {footerAlign === 'start' && (
          <Button
            className="schema-form-drawer__cancel"
            aria-label={resolvedCancelText}
            disabled={isSubmitting}
            onClick={confirmClose}
          >
            {resolvedCancelText}
          </Button>
        )}
      </Space>
    </Flex>
  );
  const headerExtra =
    actionsPlacement === 'header' ? (
      <Flex
        className="schema-form-drawer__header-actions"
        align="center"
        gap="small"
        wrap
      >
        {extra}
        {footer}
      </Flex>
    ) : (
      extra
    );
  const body = (
    <div
      className={['schema-form-drawer__body', bodyClassName]
        .filter(Boolean)
        .join(' ')}
    >
      {leadingContent}
      {statusMessages.map((statusMessage) => (
        <Alert
          key={statusMessage.key}
          title={statusMessage.message}
          showIcon
          type={statusMessage.type}
        />
      ))}
      {submitError ? <Alert title={submitError} showIcon type="error" /> : null}
      <Form<SchemaFormValues>
        disabled={disabled}
        form={form}
        initialValues={resolvedInitialValues}
        layout="vertical"
        onValuesChange={(changed, values) =>
          onValuesChange?.(
            values as SchemaFormValues,
            changed as SchemaFormValues,
            context
          )
        }
      >
        {schema.fields.map((field) =>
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
            <Form.Item
              extra={field.description}
              key={field.key}
              label={field.label}
            >
              <SchemaTemplateReadOnlyControl
                field={field}
                form={form}
                initialValues={resolvedInitialValues}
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
        )}
      </Form>
      {trailingContent}
    </div>
  );

  if (resizable) {
    return (
      <ResizableDrawer
        destroyOnClose
        extra={headerExtra}
        defaultWidth={initialResizableWidth}
        footer={actionsPlacement === 'footer' ? footer : undefined}
        maxWidth={maxWidth}
        minWidth={minWidth}
        open={open}
        resizeLabel={resizeLabel ?? t('auto.resize_drawer')}
        rootClassName={['schema-form-drawer', rootClassName]
          .filter(Boolean)
          .join(' ')}
        title={drawerTitle(title, subtitle)}
        onClose={confirmClose}
      >
        {body}
      </ResizableDrawer>
    );
  }

  return (
    <Drawer
      className="schema-form-drawer"
      destroyOnHidden
      extra={headerExtra}
      footer={actionsPlacement === 'footer' ? footer : undefined}
      open={open}
      placement="right"
      rootClassName={rootClassName}
      title={drawerTitle(title, subtitle)}
      size={width}
      onClose={confirmClose}
    >
      {body}
    </Drawer>
  );
}
