import { createInstance } from 'i18next';
import { expect, test } from 'vitest';
import en_US from '../../i18n/en_US.json';
import zh_Hans from '../../i18n/zh_Hans.json';
import { extensionSourceLabel } from '../../pages/settings-page/extension-center-presentation';

test.each([
  ['en_US', 'Mirror', 'Configured proxy'],
  ['zh_Hans', '镜像', '已配置的代理']
])(
  'localizes configured catalog endpoints in %s',
  async (lng, mirror, proxy) => {
    const i18n = createInstance();
    await i18n.init({
      lng,
      fallbackLng: false,
      resources: {
        en_US: { translation: en_US },
        zh_Hans: { translation: zh_Hans }
      }
    });
    expect(
      ['configured_mirror', 'configured_proxy', 'future_source'].map((source) =>
        extensionSourceLabel(source, (key) => i18n.t(key))
      )
    ).toEqual([mirror, proxy, 'future_source']);
  }
);
