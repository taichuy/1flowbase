import { useTranslation } from 'react-i18next';
import type { ReactNode } from 'react';

import { ResizableDrawer } from '../../../../shared/ui/resizable-drawer/ResizableDrawer';

const DEFAULT_DETAIL_DRAWER_WIDTH = 980;
const MIN_DETAIL_DRAWER_WIDTH = 720;
const MAX_DETAIL_DRAWER_WIDTH = 1280;

export function DataModelDetailDrawer({
  children,
  footer,
  title,
  onClose
}: {
  children: ReactNode;
  footer: ReactNode;
  title: ReactNode;
  onClose: () => void;
}) {
  const { t } = useTranslation('settings');
  return (
    <ResizableDrawer
      defaultWidth={DEFAULT_DETAIL_DRAWER_WIDTH}
      minWidth={MIN_DETAIL_DRAWER_WIDTH}
      maxWidth={MAX_DETAIL_DRAWER_WIDTH}
      open
      title={title}
      footer={footer}
      destroyOnClose
      rootClassName="data-model-panel__detail-drawer"
      resizeLabel={t('auto.resize_data_model_details')}
      onClose={onClose}
    >
      {children}
    </ResizableDrawer>
  );
}
