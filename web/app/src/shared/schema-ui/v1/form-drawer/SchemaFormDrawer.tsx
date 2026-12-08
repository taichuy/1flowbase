import { Alert, Button, Drawer, Flex, Form, Space } from 'antd';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';

import { i18nText } from '../../../i18n/text';
import { ResizableDrawer } from '../../../ui/resizable-drawer/ResizableDrawer';
import type {
  PluginFormSchema,
  PluginFormValue
} from '../contracts/plugin-form-schema';

import { SchemaFormFields } from './SchemaFormFields';
import { useSchemaFormSession } from './use-schema-form-session';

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
  const { form, context, resolvedInitialValues, isSubmitting, errorMessage } =
    useSchemaFormSession({
      initialValues,
      onBeforeSubmit,
      onCancel,
      onSubmit,
      onSubmitError,
      onSubmitSuccess,
      open,
      schema,
      submitting
    });
  const initialResizableWidth =
    defaultWidth ??
    (typeof width === 'number' ? width : DEFAULT_SCHEMA_FORM_DRAWER_WIDTH);
  const resolvedSubmitText = submitText ?? i18nText('schemaUi', 'auto.save');
  const resolvedCancelText = cancelText ?? i18nText('schemaUi', 'auto.cancel');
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
            onClick={context.close}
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
          onClick={() => void context.submit()}
        >
          {resolvedSubmitText}
        </Button>
        {footerAlign === 'start' && (
          <Button
            className="schema-form-drawer__cancel"
            aria-label={resolvedCancelText}
            disabled={isSubmitting}
            onClick={context.close}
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
      {errorMessage !== null ? (
        <Alert title={errorMessage} showIcon type="error" />
      ) : null}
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
        <SchemaFormFields
          form={form}
          schema={schema}
          initialValues={resolvedInitialValues}
          templateContext={templateContext}
        />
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
        onClose={context.close}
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
      onClose={context.close}
    >
      {body}
    </Drawer>
  );
}
