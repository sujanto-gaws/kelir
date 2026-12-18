/**
 * RFC 6901 JSON Pointers, and the conversion from the dotted paths Kelir's API
 * addresses a detail by (ADR-0056 §2).
 *
 * **Kelir's API keeps its dotted paths** — `line_items.2.product_sku`,
 * `definition.states.1.task.assignment.roleCode` (JFSS §10.3). The builders
 * and the renderer address an element by pointer, so a host converts a detail
 * with `detailPathToPointer`, stripping the request-body prefix it knows.
 */

/** One reference token, escaped: `~` as `~0` and `/` as `~1`, in that order. */
export function escapeToken(token: string): string {
  return token.replace(/~/g, '~0').replace(/\//g, '~1')
}

/** One reference token, unescaped: `~1` before `~0`, so `~01` reads `~1`. */
export function unescapeToken(token: string): string {
  return token.replace(/~1/g, '/').replace(/~0/g, '~')
}

/** The pointer for a list of tokens; `''` for none, the whole document. */
export function formatPointer(tokens: readonly (string | number)[]): string {
  return tokens.map((token) => `/${escapeToken(String(token))}`).join('')
}

/**
 * The tokens of a pointer. Throws on one that neither is empty nor starts with
 * `/`, which RFC 6901 §3 does not allow.
 */
export function parsePointer(pointer: string): string[] {
  if (pointer === '') {
    return []
  }

  if (!pointer.startsWith('/')) {
    throw new Error(`Not a JSON Pointer: ${JSON.stringify(pointer)}`)
  }

  return pointer.slice(1).split('/').map(unescapeToken)
}

/** The pointer one level up, or `null` for the whole document. */
export function parentPointer(pointer: string): string | null {
  if (pointer === '') {
    return null
  }

  return pointer.slice(0, pointer.lastIndexOf('/'))
}

/**
 * The pointer for a Kelir detail path.
 *
 * `prefix`, when given, is the request-body member the path starts under —
 * `definition` for a form or workflow definition — and is stripped, so the
 * pointer addresses the document being edited. A path outside the prefix
 * yields `null`: it addresses nothing the builder draws. A segment holding `~`
 * or `/` is escaped; a dotted path cannot carry a `.` inside a segment, so none
 * is split that should not be.
 */
export function detailPathToPointer(path: string, prefix?: string): string | null {
  let rest = path

  if (prefix) {
    if (rest === prefix) {
      return ''
    }

    if (!rest.startsWith(`${prefix}.`)) {
      return null
    }

    rest = rest.slice(prefix.length + 1)
  }

  return rest === '' ? '' : formatPointer(rest.split('.'))
}
