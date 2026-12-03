import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { transformWithOxc, type Plugin } from 'vite';
import { compileNativeReactComponent } from '../../packages/page-runtime/src/native-react-compiler/component-compiler.ts';

import { defaultLoginImports } from '../src/features/auth/lib/default-login-imports.ts';

const virtualId = 'virtual:1flowbase-default-login-artifact';
const passwordId = 'virtual:1flowbase-default-password';
const translationsId = 'virtual:1flowbase-auth-translations';
const openingCopyId = 'virtual:1flowbase-opening-copy';

export function publicSignInPlugin(root: string): Plugin {
  const template = path.resolve(
    root,
    '../../api/crates/control-plane/src/auth/public_ui_blocks/password_local.tsx'
  );
  return {
    name: '1flowbase-public-sign-in',
    resolveId: {
      // Run before Vite's dependency resolver AND ordinary aliases (including
      // the test/browser Antd ESM alias). Otherwise the bare import escapes to
      // real Antd before this importer-scoped fast-path alias is considered.
      order: 'pre',
      handler(id, importer) {
        if (
          id === virtualId ||
          id === passwordId ||
          id === translationsId ||
          id === openingCopyId
        )
          return '\0' + id;
        // This alias belongs ONLY to the build-time official template. Custom
        // providers and the legacy artifact registry still receive real Antd.
        if (
          importer === '\0' + passwordId &&
          (id === 'antd' || id === '@ant-design/icons')
        ) {
          return path.resolve(
            root,
            'src/features/auth/components/default-password/primitives.tsx'
          );
        }
      }
    },
    async load(id) {
      if (id === '\0' + openingCopyId) {
        const readLocale = (locale: string) => {
          const file = path.resolve(root, `src/features/auth/i18n/${locale}.json`);
          this.addWatchFile(file);
          return JSON.parse(readFileSync(file, 'utf8')) as {
            auto: { product_tagline: string };
            sign_in: { footer: string };
          };
        };
        const en = readLocale('en_US');
        const zh = readLocale('zh_Hans');
        return [
          `export const enTagline = ${JSON.stringify(en.auto.product_tagline)};`,
          `export const zhTagline = ${JSON.stringify(zh.auto.product_tagline)};`,
          `export const enFooter = ${JSON.stringify(en.sign_in.footer)};`,
          `export const zhFooter = ${JSON.stringify(zh.sign_in.footer)};`
        ].join('\n');
      }
      if (id === '\0' + translationsId) {
        // A build-time projection of the same catalogs, not a second dictionary.
        // The full auth namespace (including MCP) stays in the lazy appI18n graph.
        return ['en_US', 'zh_Hans']
          .map((locale) => {
            const file = path.resolve(
              root,
              `src/features/auth/i18n/${locale}.json`
            );
            this.addWatchFile(file);
            const { sign_in, external_auth, auto } = JSON.parse(
              readFileSync(file, 'utf8')
            );
            return `export const ${locale} = ${JSON.stringify({ sign_in, external_auth, auto })};`;
          })
          .join('\n');
      }
      if (id === '\0' + passwordId) {
        this.addWatchFile(template);
        const source = readFileSync(template, 'utf8');
        // Compile the backend's TSX verbatim: no separate form/business logic,
        // browser evaluator, serialized program or sandbox capability runtime.
        const compiled = await transformWithOxc(source, template, {
          lang: 'tsx',
          jsx: { runtime: 'automatic' },
          sourcemap: true
        });
        const sha256 = createHash('sha256').update(source).digest('hex');
        // Reuse the existing pure SHA implementation, NOT the runtime barrel.
        const hashModule = path.resolve(
          root,
          '../packages/page-runtime/src/sha256.ts'
        );
        return {
          ...compiled,
          code: `${compiled.code}\nexport const sourceSha256 = ${JSON.stringify(sha256)};\nexport { sha256Text } from ${JSON.stringify(hashModule)};`
        };
      }
      if (id !== '\0' + virtualId) return;
      this.addWatchFile(template);
      const result = compileNativeReactComponent(
        readFileSync(template, 'utf8'),
        defaultLoginImports
      );
      if (!result.ok) {
        this.warn(
          'Default login is not precompiled; the browser compiler will handle it.'
        );
        return 'export default null;';
      }
      return `export default ${JSON.stringify(result.artifact)};`;
    }
  };
}
