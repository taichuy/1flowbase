import XMarkdown, { type ComponentProps } from '@ant-design/x-markdown';

// Imported instructions may contain tracking images. Render only their alt text.
const TEXT_IMAGES = {
  img: ({ alt }: ComponentProps) => <>{typeof alt === 'string' ? alt : null}</>
};
const MARKDOWN_CONFIG = {
  breaks: true,
  gfm: true
};
const STREAMING_MARKDOWN = { hasNextChunk: true };
const STATIC_MARKDOWN = { hasNextChunk: false };

export function DebugMarkdownContent({
  content,
  className,
  disableImages = false,
  streaming = false
}: {
  content: string;
  className?: string;
  disableImages?: boolean;
  streaming?: boolean;
}) {
  return (
    <XMarkdown
      className={className}
      config={MARKDOWN_CONFIG}
      components={disableImages ? TEXT_IMAGES : undefined}
      content={content}
      disableDefaultStyles
      escapeRawHtml
      streaming={streaming ? STREAMING_MARKDOWN : STATIC_MARKDOWN}
    />
  );
}
