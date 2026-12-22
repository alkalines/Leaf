## ADDED Requirements

### Requirement: Files page tools live in the table toolbar
The server Files page SHALL offer its file tools (Search files, Create directory, Copy, Pull URL, Compress, Decompress, and Create signed URL) from a More menu in the files table toolbar, each item gated by the same server permission as its operation, and SHALL NOT render a separate File tools section. Clearing search results and the signed URL SHALL be offered beside those results while they are shown.

#### Scenario: Tools open from the More menu
- **WHEN** a user with file create and archive access opens the server Files page and opens the More menu in the files table toolbar
- **THEN** Search files, Create directory, Copy, Pull URL, Compress, Decompress, and Create signed URL are listed, choosing one opens its form sheet, and no File tools section is rendered

#### Scenario: Tools follow server permissions
- **WHEN** a subuser without file create or archive access opens the More menu
- **THEN** Create directory, Copy, Pull URL, Compress, and Decompress are not offered, while Search files and Create signed URL remain

#### Scenario: Results can be cleared where they appear
- **WHEN** a file search returns results or a signed URL is created
- **THEN** a Clear results button appears beside them, and choosing it hides the results and the signed URL
