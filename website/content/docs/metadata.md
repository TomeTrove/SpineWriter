---
title: "Metadata and cover"
description: "Edit a book's details and cover, and find it online."
section: User guide
order: 3
---

# Metadata and cover

The Metadata tab opens first, and shows the book's details. Choose **Edit** in the top right to change them. In the form, each change is written into the package file as you leave a field. Choose **Done** to go back to the details.

The details page shows the cover, the authors and other contributors (grouped by role), the series and collections, subjects, description, publisher, dates, ISBN, rights, and the web links and sources. Each address has an **Open** button. Empty fields are left out.

Under the authors, the **Read** button opens the book in the Reader at its first item in reading order.

![The Metadata tab with a cover](/screenshots/metadata.png)

## Fields

- **Title**, **Language** and **Publication date**
- **Authors and contributors** is one list. Each row has a name and a role. Authors come first in the book. Other roles are narrator (audiobook reader), translator, illustrator, editor and any other role you add in [Settings](#settings). Add or remove rows as you need.
- **Publisher**, **Subjects**, **Description** and **Rights**
- **Series** and **Number in series** (for example 2 or 1.5) record the book's place in a series.
- **ISBN** is the book's ISBN-10 or ISBN-13. Hyphens and spaces are fine. The check digit is verified before the book is saved, and a wrong one shows an error. The ISBN is stored as a second identifier, marked as an ISBN the way EPUB 3 specifies. Clear the field to remove it.
- **Identifier** is the book's own identifier, shown for reference, and cannot be changed here.
- **Web links** are web pages about the book, such as its page on a publisher's site or the author's page about it. Add as many as you need. Each is stored as a related resource (`dc:relation`).
- **Source** records where the book came from, such as the page it was downloaded from. Each is stored as `dc:source`. A source does not have to be a web address (a print citation works too).

Empty rows are dropped when the book is saved. Each row of Web links and Source has an **Open** button that opens the address in your default browser. It is enabled only for addresses starting with `https://` or `http://`.

## Find a book online

**Find online…** (beside the cover buttons on the Edit page) searches Open Library and Google Books for the book. It starts with the ISBN if the book has one, otherwise the title and first author. You can change the search text.

Only the search text is sent, to those two services. Nothing else from the book leaves your computer, and nothing is sent until you press Search.

Choosing a result compares it with the book. Each field the book is missing is ticked, so one click fills the gaps. A field that already has a different value starts unticked, so nothing is overwritten unless you tick it. Subjects and the web link are only added to. The cover is shown beside the book's own cover, and is used only when its row is ticked.

**Apply selected** writes the ticked fields as ordinary edits, so **Undo** and **Save** work as usual. If one of the services does not answer, its name and the reason are shown above the results, and the other service's results still appear. Google Books sometimes limits how often it can be asked; try again in a minute.

## Subjects

Each subject row has three parts:

- **Heading**: the subject itself, for example "FICTION / Occult & Supernatural". Type any heading, or pick a suggestion from the list.
- **Scheme**: the classification it comes from, such as BISAC. Leave it empty for a plain subject. A scheme can also be a web address.
- **Code**: the code for the heading within that scheme, such as `FIC024000`. This box is only available once a scheme is set, because a code means nothing without one.

Picking a suggestion that has a scheme fills in all three parts. The scheme and code are written to the package file the way EPUB 3 specifies, so other readers and libraries can use them.

## Cover

The cover appears at the top of the tab.

- **Add cover…** or **Change cover…** chooses an image (jpg, png, gif, webp or svg). The image is copied into the book's `images` folder when you save, and the package file marks it as the cover, for both EPUB 3 and EPUB 2 readers.
- **Remove cover** clears the cover mark. The image stays in the book as an ordinary file.

The preview shows the chosen image straight away, before you save.

## Settings

Settings > **Metadata** holds the choices the Metadata tab offers. They are saved in `settings.json`, next to the formatting settings.

- **Subject suggestions**: the headings offered as you type a subject, each with an optional scheme and code. Use **Reset to built-in list** to go back to the defaults. Clear a suggestion's heading to remove it.
- **Subject schemes**: the schemes offered in the Scheme box.
- **Contributor roles**: each role is a MARC relator code (three lowercase letters, such as `edt` for editor) and a label. Authors cannot be removed. A book that uses a role no longer in this list still shows it, so nothing is lost.
- **New book**: the language and rights text filled in when you create a book. Leave rights empty to add none.

To back up or share these choices, open the file from Settings > General with **Show in file explorer**.
