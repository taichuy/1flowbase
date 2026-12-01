// Preserve offsets and newlines while removing text that cannot be Rust code.
function maskRustText(source) {
  // Match only openings; ordinary code and lifetimes pass through untouched.
  const token = /\/\/|\/\*|(?:br|cr|r)(#*)"|"|'(?:\\(?:u\{[0-9a-fA-F_]+\}|x[0-9a-fA-F]{2}|[^\r\n])|[^'\\\r\n])'/gu;
  const chars = source.split('');
  for (let match; (match = token.exec(source));) {
    const [opening, hashes] = match;
    const start = match.index;
    let i = token.lastIndex;
    if (opening === '//') {
      const end = source.indexOf('\n', i);
      i = end < 0 ? source.length : end;
    } else if (opening === '/*') {
      let depth = 1;
      while (i < source.length && depth > 0) {
        if (source.startsWith('/*', i)) { depth += 1; i += 2; }
        else if (source.startsWith('*/', i)) { depth -= 1; i += 2; }
        else i += 1;
      }
    } else if (hashes !== undefined) {
      const end = source.indexOf(`"${hashes}`, i);
      i = end < 0 ? source.length : end + hashes.length + 1;
    } else if (opening === '"') {
      while (i < source.length) {
        if (source[i] === '\\') i += 2;
        else if (source[i++] === '"') break;
      }
    }
    for (let j = start; j < i; j++) if (chars[j] !== '\n' && chars[j] !== '\r') chars[j] = ' ';
    if (hashes !== undefined || opening === '"') {
      chars[start] = '"';
      if (hashes !== undefined || source[i - 1] === '"') chars[i - 1] = '"';
    }
    token.lastIndex = i;
  }
  return chars.join('');
}

// Three-valued evaluation with test=false: only a definitely false condition
// proves that an item cannot be compiled into any production configuration.
function isTestOnlyCfg(attribute) {
  const match = attribute.match(/^#\s*\[\s*cfg\s*\(([\s\S]*)\)\s*\]$/u);
  if (!match) return false;
  const tokens = match[1].match(/[A-Za-z_][A-Za-z_0-9]*|[(),=]|"(?:[^"\\]|\\.)*"/gu) || [];
  let cursor = 0;
  const parse = () => {
    const name = tokens[cursor++];
    if (!name || !/^[A-Za-z_]/u.test(name)) throw new Error('invalid cfg');
    if (tokens[cursor] === '(') {
      cursor += 1;
      const values = [];
      while (tokens[cursor] !== ')') {
        values.push(parse());
        if (tokens[cursor] !== ',') break;
        cursor += 1;
      }
      if (tokens[cursor++] !== ')') throw new Error('unclosed cfg');
      if (name === 'all') return values.includes(false) ? false : values.every(v => v === true) ? true : null;
      if (name === 'any') return values.includes(true) ? true : values.every(v => v === false) ? false : null;
      if (name === 'not' && values.length === 1) return values[0] === null ? null : !values[0];
      return null;
    }
    if (tokens[cursor] === '=') {
      cursor += 1;
      if (!tokens[cursor++]?.startsWith('"')) throw new Error('invalid cfg value');
      return null;
    }
    return name === 'test' ? false : null;
  };
  try { return parse() === false && cursor === tokens.length; }
  catch { return false; }
}

module.exports = { maskRustText, isTestOnlyCfg };

// Mask exactly the attributed item, preserving code after its closing delimiter.
// Strings/comments have already been masked, so delimiters here are syntax.
function maskTestOnlyItems(code) {
  code = unwrapTestSupportItems(code);
  const chars = code.split('');
  const attributeSpans = [...code.matchAll(/#\s*\[/gu)].map(match => ({
    start: match.index,
    end: delimitedEnd(code, match.index + match[0].length - 1),
  })).filter(span => span.end !== null);
  const attributes = /#\s*\[\s*cfg\s*\(([^\]]*)\)\s*\]/gu;
  for (const match of code.matchAll(attributes)) {
    if (!isTestOnlyCfg(match[0])) continue;
    let cursor = match.index + match[0].length;
    // Other attributes still belong to the same item.
    while (true) {
      while (/\s/u.test(code[cursor] || '') && cursor < code.length) cursor += 1;
      const attribute = /^#\s*\[/u.exec(code.slice(cursor));
      if (!attribute) break;
      const end = delimitedEnd(code, cursor + attribute[0].length - 1);
      if (end === null) break;
      cursor = end;
    }
    const declaration = code.slice(cursor).replace(/^(?:pub\b\s*(?:\([^)]*\)\s*)?)?(?:(?:async|unsafe|default|const)\s+)*(?:extern\s+"[^"]*"\s+)?/u, '');
    const blockItem = /^(?:fn|mod|impl|struct|enum|trait|union|macro_rules)\b/u.test(declaration);
    // Fields and enum variants end at commas; declarations such as const/use end at semicolons.
    const commaItem = !blockItem && !/^(?:const|static|use|type|let)\b/u.test(code.slice(cursor));
    let parentheses = 0;
    let brackets = 0;
    let braces = 0;
    let body = false;
    let angles = 0;
    let end = null;
    for (; cursor < code.length; cursor += 1) {
      const char = code[cursor];
      if (blockItem && !body && char === '<') angles += 1;
      else if (blockItem && !body && char === '>' && code[cursor - 1] !== '-' && angles > 0) angles -= 1;
      else if (char === '(') parentheses += 1;
      else if (char === ')') parentheses -= 1;
      else if (char === '[') brackets += 1;
      else if (char === ']') brackets -= 1;
      else if (char === '{') { braces += 1; if (angles === 0 && parentheses === 0 && brackets === 0) body = true; }
      else if (char === '}') {
        braces -= 1;
        if (blockItem && body && braces === 0 && parentheses === 0 && brackets === 0 && angles === 0) { end = cursor + 1; break; }
        if (braces < 0) break;
      } else if ((char === ';' || (commaItem && char === ',')) && braces === 0 && parentheses === 0 && brackets === 0) {
        end = cursor + 1; break;
      }
    }
    // Unrecognized/incomplete syntax stays visible rather than hiding production code.
    if (end === null) continue;
    // Remove the entire attributed item, including attributes preceding cfg.
    // Otherwise a leftover derive could accidentally attach to the next item.
    let start = match.index;
    for (let index = attributeSpans.length - 1; index >= 0; index -= 1) {
      const span = attributeSpans[index];
      if (span.end <= start && /^\s*$/u.test(code.slice(span.end, start))) start = span.start;
    }
    for (let i = start; i < end; i += 1) if (chars[i] !== '\n' && chars[i] !== '\r') chars[i] = ' ';
  }
  return chars.join('');
}

module.exports.maskTestOnlyItems = maskTestOnlyItems;

// Find the end of one balanced Rust token tree in already masked source.
function delimitedEnd(code, start) {
  const pairs = { '(': ')', '[': ']', '{': '}' };
  if (!pairs[code[start]]) return null;
  const stack = [];
  for (let cursor = start; cursor < code.length; cursor += 1) {
    const char = code[cursor];
    if (pairs[char]) stack.push(pairs[char]);
    else if (')]}'.includes(char)) {
      if (stack.pop() !== char) return null;
      if (stack.length === 0) return cursor + 1;
    }
  }
  return null;
}

module.exports.delimitedEnd = delimitedEnd;

// Gateway's visibility macro forwards its attributes and the same single item.
// Expose that item to the existing cfg evaluator without treating the macro name
// as evidence of test-only code. All character offsets/newlines stay unchanged.
function unwrapTestSupportItems(code) {
  const chars = code.split('');
  const mask = (start, end) => {
    for (let i = start; i < end; i += 1) if (chars[i] !== '\n' && chars[i] !== '\r') chars[i] = ' ';
  };
  for (const match of code.matchAll(/\btest_support_item!\s*\{\s*(?:pub(?:\s*\([^)]*\))?\s*)?,\s*\[/gu)) {
    const attributesStart = match.index + match[0].length - 1;
    const attributesEnd = delimitedEnd(code, attributesStart);
    const wrapperEnd = delimitedEnd(code, code.indexOf('{', match.index));
    if (attributesEnd === null || wrapperEnd === null || attributesEnd >= wrapperEnd) continue;
    mask(match.index, attributesStart + 1);
    mask(attributesEnd - 1, attributesEnd);
    mask(wrapperEnd - 1, wrapperEnd);
  }
  return chars.join('');
}
