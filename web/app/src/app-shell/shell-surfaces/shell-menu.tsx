import type { ConsoleShellSurfaceSummary } from '@1flowbase/api-client';
import CompassOutlined from '@ant-design/icons/es/icons/CompassOutlined';
import BookOutlined from '@ant-design/icons/es/icons/BookOutlined';
import BulbOutlined from '@ant-design/icons/es/icons/BulbOutlined';
import QuestionCircleOutlined from '@ant-design/icons/es/icons/QuestionCircleOutlined';
import RocketOutlined from '@ant-design/icons/es/icons/RocketOutlined';
import AppstoreOutlined from '@ant-design/icons/es/icons/AppstoreOutlined';
import { resolveAppLocale } from '../../shared/i18n/locales';

const icons = {
  compass: CompassOutlined,
  book: BookOutlined,
  bulb: BulbOutlined,
  question: QuestionCircleOutlined,
  rocket: RocketOutlined,
  appstore: AppstoreOutlined
};

export function surfaceMenuItems(
  surfaces: readonly ConsoleShellSurfaceSummary[],
  language?: string
) {
  return surfaces.flatMap(({ surface_id, menu_entry }) => {
    if (menu_entry?.slot !== 'account_menu') return [];
    const Icon =
      menu_entry.icon && Object.hasOwn(icons, menu_entry.icon)
        ? icons[menu_entry.icon]
        : null;
    return [
      {
        key: `surface:${surface_id}`,
        label:
          resolveAppLocale(language) === 'zh_Hans'
            ? menu_entry.label_zh || menu_entry.label
            : menu_entry.label,
        icon: Icon ? <Icon /> : undefined
      }
    ];
  });
}
