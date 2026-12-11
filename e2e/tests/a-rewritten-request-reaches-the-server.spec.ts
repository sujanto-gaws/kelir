import { expect, test } from '@playwright/test'

import { runSuffix } from '../support/api'
import { credentials } from '../support/env'
import { fetchRewritten } from '../support/intercept'

/**
 * `fetchRewritten` sends what it was given, with the browser's headers (#1031).
 *
 * Two security tests rest on it: `a-form-is-submitted.spec.ts` and
 * `build-a-nested-form-with-expressions.spec.ts` rewrite a request in flight
 * and assert that the server stored its own arithmetic. **Neither can tell
 * whether the rewrite reached the server**: had the helper sent the browser's
 * own, honest body, the server would have stored the same right numbers and
 * both would still pass. #1031's campaign showed exactly that.
 *
 * So the helper is checked on a request whose answer depends on its body. The
 * browser signs in with the administrator's real credentials, and the body is
 * rewritten to a user who does not exist: only the rewritten body is refused
 * with 401. A sign-in sent without the browser's headers loses its
 * `Content-Type` and is refused with 415, so this is red for that as well.
 *
 * One failed sign-in, for a username nobody holds: the limiter counts failures
 * (`middleware/rate_limit.rs`), and one is far inside its allowance.
 */
const nobody = `nobody-${runSuffix()}`.toLowerCase()

test('a rewritten request reaches the server as rewritten, with the browser headers', async ({
  page,
}) => {
  let answered: { status: number; code?: string } | undefined

  await page.route('**/auth/login', async (route) => {
    const body = route.request().postDataJSON() as Record<string, unknown>

    const response = await fetchRewritten(route, JSON.stringify({ ...body, username: nobody }))
    const envelope = (await response.json()) as { error?: { code?: string } }

    answered = { status: response.status(), code: envelope.error?.code }

    await route.fulfill({ response })
  })

  const { username, password } = credentials()

  await page.goto('/login')
  await page.getByLabel('Username or email').fill(username)
  await page.getByLabel('Password').fill(password)
  await page.getByRole('button', { name: 'Sign in' }).click()

  await expect
    .poll(() => answered, { message: 'the server answered the rewritten sign-in' })
    .toBeDefined()

  expect(answered, 'the server saw the rewritten username, not the real one').toEqual({
    status: 401,
    code: 'UNAUTHORIZED',
  })
  await expect(page).toHaveURL(/\/login/)
})
