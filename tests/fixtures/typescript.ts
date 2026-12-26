export type JsonValue = number | string | boolean | Array<JsonValue> | { [key in string]: JsonValue } | null;

/**
 * An entry of the log as a page lists it: who did what with which token, and how it ended.
 */
export type McpActionEntry = { id: number, created_at: string, 
/**
 * Whose token it was, by the name they had then.
 */
holder: string, 
/**
 * Where to see them, while they are still there and whoever looks may.
 */
holder_href: string | null, 
/**
 * What the holder is, when it isn't a user, such as a service account.
 */
holder_kind: string | null, 
/**
 * Done in the browser rather than through a token.
 */
via_browser: boolean, 
/**
 * Who did it in the browser.
 */
by: string | null, 
/**
 * The token it came with, by the name it had then; empty for one made in the browser or by an agent.
 */
token: string, 
/**
 * Whom the agent acted for, when an agent did it through an entrance of the application.
 */
agent: string | null, 
/**
 * The agent's session, if it named one.
 */
session: string | null, tool: string, arguments: JsonValue, outcome: McpActionOutcome, };

/**
 * How a call ended.
 */
export type McpActionOutcome = "done" | "invalid" | "denied" | "failed" | "suggested";

/**
 * What the log sorts by: only the time, which its indexes cover.
 */
export type McpActionSort = "created";

/**
 * An area offered for a new token: one switched off, or all while MCP is, is shown but can't be chosen.
 */
export type McpArea = { 
/**
 * The stable name stored with each token.
 */
name: string, 
/**
 * What people read on the page, in English: the page translates it.
 */
label: string, 
/**
 * Whether a new token reaches it unless its owner unticks it.
 */
preselected: boolean, 
/**
 * Whether it is switched off for now.
 */
closed: boolean, };

/**
 * How far tokens reach into an [area](McpArea), as the installation's administrator switched it.
 */
export type McpAreaState = "on" | "read_only" | "off";

/**
 * Which way a list is sorted, as `direction` in the URL.
 */
export type McpDirection = "asc" | "desc";

/**
 * A token as a page lists it, with the URL that revokes it.
 */
export type McpToken = { id: number, name: string, areas: Array<McpTokenArea>, 
/**
 * Given every ability, so every area its account may reach, also one added later.
 */
every_area: boolean, access: McpTokenAccess, created_at: string, last_used_at: string | null, 
/**
 * The client that used it last, as it introduced itself.
 */
last_client: string | null, 
/**
 * Used within the last ten minutes.
 */
connected: boolean, expires_at: string, expired: boolean, 
/**
 * Where to revoke it; none for whoever may only look.
 */
revoke: string | null, 
/**
 * Whose it is, among everyone's tokens, and where to see them.
 */
holder?: McpTokenHolder, };

/**
 * How far a token may act within its areas.
 */
export type McpTokenAccess = "read" | "read_write";

/**
 * An area a token reaches, as the application declares it.
 */
export type McpTokenArea = { name: string, label: string, };

/**
 * Whose a token is, among everyone's tokens.
 */
export type McpTokenHolder = { name: string, 
/**
 * Where to see them, if the person asking may.
 */
href: string | null, 
/**
 * What the holder is, when it isn't a user, such as a service account.
 */
kind: string | null, };

/**
 * What the list of tokens sorts by, as `sort` in the URL.
 */
export type McpTokenSort = "last_used" | "name" | "created";

/**
 * How a token stands, as the list filters by it.
 */
export type McpTokenStatus = "connected" | "idle" | "expired";

