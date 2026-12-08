import { Form, Modal } from 'antd';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { i18nText } from '../../../i18n/text';
import type { PluginFormSchema } from '../contracts/plugin-form-schema';
import type {
  SchemaFormDrawerContext,
  SchemaFormDrawerProps,
  SchemaFormValues
} from './SchemaFormDrawer';

function defaultValuesFromSchema(schema: PluginFormSchema): SchemaFormValues {
  return Object.fromEntries(
    schema.fields.flatMap((field) =>
      !(field.read_only && field.value_template) &&
      field.default_value !== undefined
        ? [[field.key, field.default_value] as const]
        : []
    )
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

export function useSchemaFormSession({
  initialValues,
  onBeforeSubmit,
  onCancel,
  onSubmit,
  onSubmitError,
  onSubmitSuccess,
  open,
  schema,
  submitting
}: Pick<
  SchemaFormDrawerProps,
  | 'initialValues'
  | 'onBeforeSubmit'
  | 'onCancel'
  | 'onSubmit'
  | 'onSubmitError'
  | 'onSubmitSuccess'
  | 'open'
  | 'schema'
  | 'submitting'
>) {
  const [form] = Form.useForm<SchemaFormValues>();
  const [localSubmitting, setLocalSubmitting] = useState(false);
  const contextRef = useRef<SchemaFormDrawerContext | null>(null);
  const isSubmitting = submitting ?? localSubmitting;
  const resolvedInitialValues = useMemo(() => {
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
  }, [initialValues, schema]);

  // Reopening the same record starts a new edit, even with the same initialValues.
  const editSession = useMemo(
    () => (open ? { initialValues: resolvedInitialValues } : null),
    [open, resolvedInitialValues]
  );
  const [submitError, setSubmitError] = useState<{
    session: typeof editSession;
    message: string;
  } | null>(null);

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
      setSubmitError({
        session: editSession,
        message: errorMessageFrom(error)
      });
      onSubmitError?.(error, context);
    } finally {
      setLocalSubmitting(false);
    }
  }, [
    currentContext,
    editSession,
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
    if (!editSession) {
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
    form.setFieldsValue(editSession.initialValues);
  }, [form, editSession]);

  return {
    form,
    context,
    resolvedInitialValues,
    isSubmitting,
    errorMessage:
      editSession && submitError?.session === editSession
        ? submitError.message
        : null
  };
}
