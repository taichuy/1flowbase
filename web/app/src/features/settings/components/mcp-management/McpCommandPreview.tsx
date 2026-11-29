import { loadVditorHighlighter } from '@1flowbase/rich-text/highlight';
import { App } from 'antd';
import { useEffect, useState } from 'react';
import 'vditor/dist/index.css';
import 'vditor/dist/js/highlight.js/styles/github.min.css';

import { i18nText } from '../../../../shared/i18n/text';
import { useClipboardCopy } from '../../../../shared/ui/clipboard/use-clipboard-copy';

export type ClientCommand = {
  title: string;
  language: string;
  command: string;
};

type Highlighter = Awaited<ReturnType<typeof loadVditorHighlighter>>;

function CommandBlock({
  command,
  highlighter
}: {
  command: ClientCommand;
  highlighter?: Highlighter;
}) {
  const { message } = App.useApp();
  const { copied, copy } = useClipboardCopy();
  const text = `${command.command}\n`;
  const highlighted = highlighter?.highlight(text, {
    language: highlighter.getLanguage(command.language)
      ? command.language
      : 'plaintext',
    ignoreIllegals: true
  });
  const label = copied
    ? i18nText('sharedUi', 'auto.copied')
    : i18nText('settingsMcpManagement', 'auto.copy_command');
  const className = `language-${command.language} hljs`;

  return (
    <>
      <h3>{command.title}</h3>
      <pre>
        <div className="vditor-copy">
          <button
            className="vditor-tooltipped vditor-tooltipped__w"
            type="button"
            aria-label={label}
            onClick={() => {
              void copy(command.command).catch(() =>
                message.error(i18nText('sharedUi', 'auto.copy_failed'))
              );
            }}
          >
            <svg aria-hidden="true" viewBox="0 0 32 32">
              <path d="M22.545 0H5.09a2.91 2.91 0 0 0-2.909 2.909v20.364H5.09V2.909h17.455zM26.909 5.818h-16A2.91 2.91 0 0 0 8 8.727v20.364A2.91 2.91 0 0 0 10.909 32h16a2.91 2.91 0 0 0 2.909-2.909V8.727a2.91 2.91 0 0 0-2.909-2.909zm0 23.273h-16V8.727h16z" />
            </svg>
          </button>
        </div>
        {highlighted ? (
          <code
            className={className}
            dangerouslySetInnerHTML={{ __html: highlighted.value }}
          />
        ) : (
          <code className={className}>{text}</code>
        )}
      </pre>
    </>
  );
}

export function McpCommandPreview({
  commands,
  ariaLabel
}: {
  commands: ClientCommand[];
  ariaLabel: string;
}) {
  const [highlighter, setHighlighter] = useState<Highlighter>();

  useEffect(() => {
    let mounted = true;
    void loadVditorHighlighter(document).then(
      (value) => {
        if (mounted) setHighlighter(value);
      },
      () => undefined
    );
    return () => {
      mounted = false;
    };
  }, []);

  return (
    <div
      aria-label={ariaLabel}
      className="mcp-client-command-preview vditor-reset"
      role="region"
    >
      {commands.map((command) => (
        <CommandBlock
          command={command}
          highlighter={highlighter}
          key={command.title}
        />
      ))}
    </div>
  );
}
