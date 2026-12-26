import {
  useFamilyActivity,
  usePluginMutationKey
} from '../../hooks/useExtensionActivity';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { switchSettingsPluginFamilyVersion } from '../../api/extensions/plugins';
import { useMutation } from '@tanstack/react-query';
import { extensionOperationErrorText } from '../../lib/extension-operation-error';
import { App, Button, Modal, Tooltip } from 'antd';
import { useTranslation } from 'react-i18next';
import { type SettingsInstalledExtension } from '../../api/extensions/extensions';

export function InstalledExtensionVersionSwitch({
  installation,
  version,
  csrfToken,
  onChanged,
  onClose
}: {
  installation: SettingsInstalledExtension;
  version: SettingsInstalledExtension['installed_versions'][number];
  csrfToken: string;
  onChanged(): Promise<void>;
  onClose(): void;
}) {
  const can = useConsoleOperationAccess();
  const { t } = useTranslation('settings');
  const { message } = App.useApp();
  const busy = useFamilyActivity(installation.catalog_id);
  const mutationKey = usePluginMutationKey();
  const mutation = useMutation({
    mutationKey,
    mutationFn: async (_activity: { catalog_id: string; task_kind: string }) =>
      switchSettingsPluginFamilyVersion(
        installation.artifact_id,
        version.id,
        csrfToken
      ),
    onSuccess: (task) => {
      if (task.status === 'succeeded') {
        message.success(t('auto.extension_operation_completed'));
        onClose();
      } else if (['failed', 'canceled', 'timed_out'].includes(task.status)) {
        message.error(t('auto.version_switching_failed'));
      }
    },
    onSettled: onChanged,
    onError: (error) => {
      message.error(extensionOperationErrorText(error, t));
    }
  });
  const disabled =
    Boolean(busy) ||
    version.is_current ||
    version.status !== 'installed' ||
    !can('plugins.families.switch');

  return (
    <Tooltip title={t('auto.extension_switch_version')}>
      <Button
        type="link"
        size="small"
        className="ext-history__action-btn"
        disabled={disabled}
        loading={mutation.isPending}
        onClick={() =>
          Modal.confirm({
            title: t('auto.extension_switch_version'),
            content: t('auto.extension_switch_version_confirmation', {
              version: version.version
            }),
            okText: t('auto.extension_switch_version'),
            cancelText: t('auto.cancel'),
            onOk: () =>
              mutation.mutate({
                catalog_id: installation.catalog_id,
                task_kind: 'switch_version'
              })
          })
        }
      >
        {t('extension_market.switch_version_short')}
      </Button>
    </Tooltip>
  );
}
