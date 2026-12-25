# rust-lsp-common

rust-lsp-common gives a Rust tool a language server for its YAML files. An OpenAPI document describes the allowed keys of each file, and the command line and the editor report the same findings.

| Layer | Content |
|---|---|
| `types` | `Document`, `Finding`, `Name`, `Target`, `Offer`, `Node` and the schema of an OpenAPI document |
| `util` | reading of YAML with the place of each word, reading of OpenAPI documents, wording of the messages |
| `port` | `Documents` returns the OpenAPI document of an address. `ProjectFiles` returns the files of one project |
| `controller` | `LanguageController` checks files, completes words and finds the definition of a name |
| `driver` | `LspDriver` speaks the language server protocol over stdin and stdout. The Cargo feature `server` switches the driver on |

A tool passes one `FileKind` for each kind of file, an adapter for each port, and an implementation of `ControllerCalls`. `ControllerCalls` adds checks that no document can describe, for example the result of another program. The example in `examples/menu` shows a complete tool with the commands `menu check DIRECTORY` and `menu lsp`.

Every `Finding` has a severity. The command line prints an error as `FILE:LINE:COLUMN: MESSAGE`, and puts `warning:` or `info:` in front of the message of the other two severities. If `ControllerCalls` returns an error, the finding `lint failed: REASON` is an error too, because nobody checked the file.

The server runs `ControllerCalls::check_on_save` in the background, so a slow check never stops the editor. An editor that offers `window.workDoneProgress` sees a progress with the title `Checking`. The progress begins when a person opens or saves a file, and it ends when every check is finished and every finding is sent. A request after the notification `didOpen` or `didSave` gets its answer after the begin of the progress.

## Cases

`cases/README.md` describes every rule and every message. The valid list of cases stands in forge below `pkg/documentcontroller/cases`, and this directory is a copy until forge has a release with the list. The test stage `unit` writes the answers of this reader to `target/answers.json`.

## Limits

- The reader knows OpenAPI 3.0. The only form of OpenAPI 3.1 that the reader knows is a list of one type and `"null"` as the value of `type`.
- In a pattern for file names, `*` stands for text inside one name and `**` for any number of directories. A pattern that starts with `**/` is compared with the absolute path of a file, so `**/e2e/cases.yaml` also finds `cases.yaml` when the root of the project is the directory `e2e`. Every other pattern starts at the root of the project. The command line accepts the start directory in every spelling, such as `e2e/`, `.` or `..`, and prints absolute paths. A search that finds no file gives a warning with the patterns on the command line, and the exit code stays 0. The search for `**` in `examples/menu/project_directory.rs` skips hidden directories, links to directories and cache directories. A cache directory contains the file `CACHEDIR.TAG`, like the directory `target` of cargo. A directory that cannot be read gives a warning on the command line, and the other files are checked. A file that cannot be read is an error for this file, and the other files are checked. If a file or a directory cannot be read, the command line reports an unknown name as a warning, because the name can be defined there.
- The server reads a message of at most 64 MiB. A longer message, a broken header or a message without `Content-Length` ends the server with exit code 1 and the reason on stderr, because the start of the next message is unknown. A message with wrong JSON gets an error answer and the server continues.
- A message with more than 1,000,000 values gets an error answer, because a small message can need much memory. The text of a file counts as one value.
- The `id` of a request is a text or a whole number of 32 bits, as in the language server protocol. Every other `id` gets an error answer.
- A hexadecimal or octal number above 128 bits is rounded.
- A file outside of every workspace root still belongs to a project. The server finds the project by the file patterns of the tool.
- The server reads the other files of a project again at each check. A change on the disk appears after the next change or save in the editor.
