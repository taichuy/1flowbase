import {
  $createParagraphNode,
  $createTextNode,
  $getRoot,
  createEditor
} from 'lexical';
import { describe, expect, test } from 'vitest';

import {
  editorStateToText,
  getTriggerContext,
  removeTriggerQueryAtDocumentEnd,
  textToEditorState
} from '../../components/bindings/template-editor/template-editor-utils';

function roundTripTemplateText(text: string) {
  const editor = createEditor({
    namespace: 'template-editor-utils-test',
    onError(error: Error) {
      throw error;
    }
  });

  editor.setEditorState(editor.parseEditorState(textToEditorState(text)));

  return editorStateToText(editor.getEditorState());
}

describe('template editor utils', () => {
  test('round trips multiline template text without expanding line breaks', () => {
    expect(roundTripTemplateText('第一行\n第二行')).toBe('第一行\n第二行');
    expect(roundTripTemplateText('第一段\n\n第二段')).toBe('第一段\n\n第二段');
  });
});

test.each<[string[], string, string]>([
  [['#', '@', '@{'], '@', '{query'],
  [['#', '@{', '@'], '@{', 'query']
])(
  'keeps the first trigger at a tied latest offset (%j)',
  (orderedTriggers, trigger, query) => {
    const editor = createEditor({
      namespace: 'trigger-ties',
      onError(error: Error) {
        throw error;
      }
    });
    const triggers = new Set(orderedTriggers);

    editor.update(
      () => {
        const text = $createTextNode('@older @{query');
        $getRoot().append($createParagraphNode().append(text));
        text.selectEnd();

        expect(getTriggerContext(triggers)).toMatchObject({
          trigger,
          triggerOffset: 7,
          query
        });
        expect(removeTriggerQueryAtDocumentEnd(triggers)).toBe(true);
        expect($getRoot().getTextContent()).toBe('@older ');
      },
      { discrete: true }
    );
  }
);
