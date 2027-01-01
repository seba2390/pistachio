# Chat vs Code

Pistachio has two modes, switched at the top of the sidebar or with ⌘1 and ⌘2 (Ctrl on Linux
and Windows). They use the same models and the same pi, but give the model very different
tools.

## The difference

Chat (⌘1)
: A conversation, like a chat assistant. The model **can't touch your computer**: it has no file
  or shell tools, and runs pi in an empty folder of its own. Its only tools are web search (while
  you turn it on), a sealed Python interpreter for exact sums, and, if you switch them on, picture
  making and the [MCP servers](../settings/mcp-servers.md) you let them use.

Code (⌘2)
: The coding agent, working in a folder. It reads and edits files and runs commands, in a
  [sandbox](sandbox.md) on this computer. Beside it you have the folder's git changes, a file
  tree and a terminal.

Use **Chat** for questions, writing, research and thinking things through. Use **Code** when the
answer is a change to files: fixing a bug, adding a feature, running tests, tidying a folder.

Both modes list their conversations in the sidebar, where you can search, rename and move them to
the trash. ⌘N starts a new one in the mode you're in.

## Things to try in Chat

**Exact numbers.** Ask "What is 17% of 2,385, and how many weekdays are there in March 2027?"
The model works it out in Python instead of guessing, and the chat shows the call as
**Computed** with the result. Expand it to see the code. The interpreter has no files, network or
programs, only the computation. Turn it off under
[Settings → General](../general.md#settings-general) → Chat mode.

**Documents.** Attach a PDF, Word or Excel file with the paperclip and ask about it. The text goes
along with your message. See [Working with documents](documents.md).

## Searching the web

The globe next to the paperclip chooses how the model uses the web, for this chat. `/websearch
off`, `/websearch search` and `/websearch deep` do the same.

Search
: A few searches and pages, then a short answer with links. Good for "what's the latest version
  of…" or "how do I…".

Deep search
: A researched report with sources. The model splits your question into sub-questions, searches
  each from several angles and reads many pages, PDFs included. Before you see the report, its
  links are tried and its claims are checked against the passages it cites, and it is corrected
  where they don't hold. Good for comparisons, overviews and questions you would otherwise spend
  an afternoon on.

### Try a deep search

1. In a new chat, click the globe and choose **Deep search**.
2. Set the effort with the slider: **Light** is quick; **Standard**, **Thorough** and **Max** read
   more pages and check more claims.
3. Ask something with several sides, like "Compare the three most popular Rust web frameworks
   for a small API: performance, maturity and learning curve."
4. While it works, the chat shows the plan, the searches, the pages it reads and the checks.
   The "Working…" line says what it's doing ("Checking the report: 12 of 40 claims").
5. The finished report appears once. The symbol at the end of the turn shows how it was
   checked.

Press Esc to stop early: you get the latest complete draft, marked as not checked.

Search works without any setup, through SearXNG, which Pistachio downloads and runs on this
computer (DuckDuckGo on Windows). To use another service (Brave or Tavily), see [Web search](../settings/web-search.md).

## When to switch to Code

Chat can't read your files. If you find yourself pasting code into a chat, open it in Code
instead: the agent can read the files itself, make the change and run the tests.

**Next:** [Your first Code session](first-code-session.md).
