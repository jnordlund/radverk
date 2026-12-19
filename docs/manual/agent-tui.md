# Pair a local agent with the TUI

First [connect an MCP client](agent-mcp.md). Pairing is optional. It lets you review proposed SQL, share selected text and monitor the paired MCP process. It grants no database permissions. Each MCP process can pair with one TUI. A TUI can host up to eight local sessions.

1. Open a workspace, for example `radverk --profile billing`. In the TUI press **Ctrl+P**, search for **Agents** and press **Enter**.
2. On **1 Sessions**, press **p** to create a single-use invitation. The code expires after two minutes. Press **p** again or close the panel with **Esc** to cancel an unused invitation.
3. Have the intended local MCP client call `pair_tui` with the displayed `code` and an `origin` label of up to 40 printable ASCII characters. Keep the code out of logs, shared transcripts and configuration. The client must run under the same OS user on the same machine.
4. Check the session number and label. The client chooses its own label. Use a fresh code for each additional client. Closing the panel keeps paired sessions connected.

The local channel uses a private Unix socket. If pairing fails, check that the invitation is current, the workspace is still open and the two processes can access the same temporary directory. Pair only when the MCP server is idle.

## Share selected context

Select SQL in the active editor or focus an object for that tab's database. Reopen **Agents**, highlight the intended session with the arrow keys and press **s**. Nothing is selected initially.

| Key | Content |
| --- | --- |
| **1** | Only the SQL selection. Radverk never substitutes the whole editor for an empty selection. |
| **2** | The focused schema object and its fields |
| **3** | A summary of plan operators and numeric metrics from a finished estimate or profile |
| **r** | Toggle masking for SQL literals, quoted names and comments |

Inspect the exact preview with **PgUp** and **PgDn**. SQL and plans can contain sensitive information. Masking can miss secrets, especially in identifiers. Check the preview even with masking enabled. **Esc** cancels. **Ctrl+S** makes the displayed text available for five minutes through `get_shared_context` on that session. The limit is 64 KiB. Radverk omits connection credentials, history, unrelated tabs and ordinary result rows. The agent can read the same share again until it expires or you replace it.

In **Sessions**, use **r** to revoke future reads or **d** to disconnect. Neither action can recall content already delivered. Disconnection expires pending proposals and requests cancellation of active MCP calls. That MCP process must pair again before it can continue. Separate CLI calls and other MCP processes remain subject to their own grants.

### Walk through a masked share

The example has one query in a maximized editor and one paired client. Start in edit mode. **Ctrl+A** selects the entire query in this tab. Before sharing, check the intended recipient and the masked customer ID.

<div class="walkthrough">
<ol>
  <li><a href="assets/agent-share-1.webp"><kbd>Ctrl+A</kbd> Select the only query in this example tab</a></li>
  <li><a href="assets/agent-share-2.webp"><kbd>Ctrl+P</kbd> Choose Agents and check the recipient in Sessions</a></li>
  <li><a href="assets/agent-share-3.webp"><kbd>s</kbd> Open the empty sharing preview</a></li>
  <li><a href="assets/agent-share-4.webp"><kbd>1</kbd> Include the selection and check that a question mark replaces 42</a></li>
  <li><a href="assets/agent-share-5.webp"><kbd>Ctrl+S</kbd> Share the preview with session #1 for five minutes</a></li>
  <li><a href="assets/agent-share-6.webp"><kbd>r</kbd> Revoke future reads in Sessions</a></li>
</ol>
</div>

## Monitor activity

Press **2** to view the 128 most recent tool calls with the session number, target when authorized, local start time, duration and outcome. Press **End** to select the latest call. Press **c** to request cancellation. Wait for the final outcome. A cancellation request can race with completion. A lost session can leave the outcome unknown. The activity list omits SQL, credentials and result values.

Use **3** to [review proposals](agent-review.md) from paired clients. If an invitation fails or a share is unavailable, see [Agent troubleshooting](agent-troubleshooting.md).
