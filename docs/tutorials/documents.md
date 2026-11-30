# Working with documents

Ask questions about a PDF, a Word file or a spreadsheet. Pistachio turns documents into
Markdown, which models read well, on this computer.

## Ask about a document in a chat

1. Start a chat (⌘1, then ⌘N).
2. Click the paperclip, or drag the file onto the message box. PDF, Word, PowerPoint, Excel,
   OpenDocument, EPUB and plain-text files work.
3. A card shows the file, with **Reading…** until its text is ready.
4. Ask your question: "Summarise this paper in five points", "Which months had the highest costs
   in this spreadsheet?", or "Turn table 3 into CSV."

The text goes to the model with your message. It isn't shown in the chat, but Edit and Retry
keep it. Click the card to open the file in the app's viewer: a PDF viewer with light and dark
pages and zoom, or a text viewer with line numbers.

You can attach several files and compare them: "What changed between these two versions of the
contract?"

## Long documents

Text up to 256 KB (about 65,000 tokens) is sent whole. Longer text is shortened: the model gets
its start, its outline and the parts that match your message, and the card says **Shortened**.
Text that doesn't fit in what's left of the model's context is always shortened.

Everything you attach counts again with each later message, so with a small local model, attach
only what the question needs. The limit is under **Long files in chats** in
[Document parsing](../settings/document-parsing.md#long-files-in-chats).

## In Code sessions

In Code, an attached PDF stays a path (an `@` mention), and the agent reads the file when it
needs it. When pi reads a PDF on this computer, it gets the same Markdown.

## When to use a better parser

The built-in reader needs no download. It reads the plain text of PDFs page by page, and Word,
PowerPoint, Excel, OpenDocument and EPUB files. For many documents that is all you need.

Switch parser under [Settings → Document parsing](../settings/document-parsing.md) when the
answers miss things that are in the file:

| If your documents are… | Try |
|---|---|
| PDFs made on a computer, with headings, columns and tables | PyMuPDF4LLM (fast, 143 MB) |
| Complex layouts, scans, Office files with tricky tables | Docling (larger, slower) |
| Academic papers: formulas, dense columns, long tables | MinerU |

```{image} /_static/screenshots/documents-parser-light.webp
:class: shot only-light
:alt: The document parsers
```

```{image} /_static/screenshots/documents-parser-dark.webp
:class: shot only-dark
:alt: The document parsers
```

Each is downloaded on request (it asks first and shows the size and license) and runs on this
computer without network. If it fails, the built-in reader takes over and the answer says so.
The extra parsers are for macOS and Linux.

:::{tip}
To see what the model gets from a file, run `pistachio --documents-tool parse paper.pdf` in a
terminal. It prints the Markdown.
:::

PDFs that [web search](chat-vs-code.md#searching-the-web) finds are read with the same parser.

**Next:** [Running several things at once](parallel-work.md).
