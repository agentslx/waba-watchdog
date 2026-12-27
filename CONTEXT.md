# SaaS Template

Generic SaaS foundation: own auth, Workspaces, Plans and billing (Paddle), admin portal, landing and legal pages, analytics with consent, AWS Lambda backend behind a Cloudflare Worker, Pulumi deployment. A product created from this template adds its own terms below (keep this file the single glossary).

## Language

### Tenancy

**Workspace**:
The tenant: the unit that owns settings, Members, the Plan and all product data. A company or a team.
_Avoid_: Account, tenant, organization, team

**Member**:
A user who belongs to a Workspace with a role (owner first; more roles later).
_Avoid_: Seat, teammate

**Profile**:
What a signed-in user sees of themselves: their user record (email, language), their Member record and the Workspace it belongs to (`GET /workspace`).
_Avoid_: Account, me

**Login Identity**:
One way a user proves who they are (email code, Google, later others), linked to exactly one user; a user can have several.
_Avoid_: Account, provider account, auth method

**Two-Step Verification**:
A second proof at sign-in, after the Login Identity: a code from the user's authenticator app, or a Recovery Code. Optional for users, required for operators of the admin portal.
_Avoid_: 2FA, two-factor, MFA (in UI text; `mfa` is fine in code and API error codes)

**Recovery Code**:
One of ten one-time codes shown once when Two-Step Verification is turned on; each replaces the authenticator app for one sign-in.
_Avoid_: Backup code

**Login Attempt**:
One request for an email code, bound to the browser that made it (HttpOnly cookie); the code works only in that browser, so nobody else can use it or lock it.
_Avoid_: Login session, code session

**Known Device**:
A browser that signed in with an email code for this email before (signed cookie). It has its own budget for new codes, so strangers who flood that email cannot lock the user out there. It grants no access by itself.
_Avoid_: Trusted device, remembered device

**Channel**:
A destination where notifications for a Workspace are delivered: Slack, Discord, Telegram or email.
_Avoid_: Integration, target

**Workspace Currency**:
The currency all money is shown in for a Workspace; set at onboarding, the owner can change it.
_Avoid_: Display currency, base currency

### Commerce

**Plan**:
A subscription tier (Free, Starter, Pro, Agency, later Scale/Enterprise).
_Avoid_: Package, tier (in code is fine)

**Entitlement**:
A limit or feature a Workspace gets from its Plan (e.g. number of projects, AI credits per month). Exceeding one never blocks the product; it only shows an upgrade prompt.
_Avoid_: Quota, permission

**Discount Code**:
A code created by an admin that reduces a Plan's price; private, never listed publicly.
_Avoid_: Coupon, promo code, voucher
