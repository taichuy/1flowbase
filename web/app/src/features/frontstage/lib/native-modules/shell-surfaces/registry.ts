import {
  Fragment,
  createElement,
  memo,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState
} from 'react';
import { jsx, jsxs } from 'react/jsx-runtime';
import {
  createNativeReactModuleRegistry,
  type NativeReactFrontendModuleRegistration
} from '@1flowbase/page-runtime/browser';

const react = Object.freeze({
  Fragment,
  createElement,
  memo,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState
});
const shellExports = [
  'useShellLocation',
  'navigate',
  'useShellTrigger',
  'useShellUiMode',
  'useShellPreferences',
  'useShellAccess',
  'useShellSpotlight',
  'spotlight'
];

// Positive list, independent of the page registry. New page capabilities never
// become available to shell components or their fetched module factories implicitly.
const host: NativeReactFrontendModuleRegistration[] = [
  {
    module_source: 'react',
    exports: ['default', ...Object.keys(react)],
    load: async () => ({ module: { ...react, default: react } })
  },
  {
    module_source: 'react/jsx-runtime',
    exports: ['Fragment', 'jsx', 'jsxs'],
    load: async () => ({ module: { Fragment, jsx, jsxs } })
  },
  {
    module_source: 'antd',
    exports: ['Button', 'Card', 'Divider', 'Flex', 'Progress', 'Space', 'Tag'],
    load: async () => {
      const { Button, Card, Divider, Flex, Progress, Space, Tag } =
        await import('antd');
      return { module: { Button, Card, Divider, Flex, Progress, Space, Tag } };
    }
  },
  {
    module_source: '@1flowbase/shell-extension',
    exports: shellExports,
    load: async () => ({ module: await import('./runtime') })
  }
];

export function createShellSurfaceModuleRegistry(
  fetched: readonly NativeReactFrontendModuleRegistration[]
) {
  // A fetched registration cannot masquerade as a host or product ABI.
  for (const { module_source } of fetched) {
    if (
      /^(?:@1flowbase\/|(?:react|react-dom|antd)(?:\/|$))/.test(module_source)
    ) {
      throw new Error(`Reserved shell module source: ${module_source}`);
    }
  }
  return createNativeReactModuleRegistry([...host, ...fetched]);
}
