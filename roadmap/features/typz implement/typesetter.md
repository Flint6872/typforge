<!--
SPDX-FileCopyrightText: 2026 Haydn Trowell
SPDX-License-Identifier: MIT-0
-->

# Typst Project Container Format (`.typz`)

This document describes a format for representing a multi-file Typst project as a single filesystem object. It is intended to be simple, portable, and suitable for use by desktop applications, particularly sandboxed applications where access to an individual file does not grant access to its containing directory.

## Motivation

A Typst project normally consists of a directory containing a root `.typ` file together with other Typst files, images, data, fonts, and other project-local resources. This works naturally for traditional desktop applications with unrestricted filesystem access. It is less convenient for sandboxed applications. For example, when a user opens `main.typ` through a file picker, a sandboxed application such as a Flatpak may receive access to that file without receiving access to the rest of the project directory. The application therefore cannot reliably resolve imports and project-local resources.

A single-file project container solves this by representing the complete project as one filesystem object. The user can grant the application access to the `.typz` file, and the application can then access the entire project contained within it.

The format is also useful independently of sandboxing: it provides a portable representation of a complete multi-file Typst project that can be exchanged between users and applications or archived as a single file.

## Design goals

The format is intended to:

- represent a complete multi-file Typst project as one file;
- preserve the project's directory structure and relative paths;
- be straightforward for applications to implement;
- use an established, widely supported container format;
- define a small, fixed set of compression methods so that conforming readers can open any conforming archive;
- allow applications to read and modify individual project files;
- provide explicit entrypoint semantics;
- record project metadata in a `typst.toml` manifest, in line with Typst's planned project manifest, so that the format can follow upstream as it develops.

## Container format

A `.typz` file is a ZIP archive.

The root of the ZIP archive is the root of the Typst project. Project files are stored directly at the corresponding paths within the archive.

Applications must use `/` as the path separator.

For example:

```text
example.typz
├── main.typ
├── chapters/
│   ├── introduction.typ
│   └── conclusion.typ
├── images/
│   └── diagram.png
└── data/
    └── data.csv
```

Extracting a `.typz` archive therefore produces an ordinary Typst project without requiring any path transformation.

### Compression

Each entry in a `.typz` archive declares its own compression method. This format restricts the permitted methods to the following:

- Stored (method 0)
- Zstandard (method 93)

Readers must support both methods.

Writers may use any of these methods, and may use different methods for different entries (for example, Stored for already-compressed images). Writers must not use any other compression method.

Readers may support additional compression methods as a recovery behavior when opening archives that do not conform to this rule. Such behavior does not alter the compression requirements defined by this format.

## Project manifest and entrypoint

The project's entrypoint is specified by a `typst.toml` file at the root of the archive, in the `[project]` table:

```toml
[project]
entrypoint = "main.typ"
```

The `entrypoint` value is a project-relative path, and must refer to a `.typ` file within the archive. Writers must include a `typst.toml` containing this entry. An archive whose `typst.toml` does not provide a valid entrypoint does not conform to the format.

`typst.toml` is an ordinary file in the project. It may contain other tables and keys (for example, tool-specific configuration), which this format does not interpret. Writers that update the entrypoint in an existing `typst.toml` should leave everything else in it unchanged. The `[project]` table is modeled on a minimal form of Typst's planned project manifest; this format will follow upstream if the final shape differs.

Applications may provide recovery or convenience behaviors when opening archives that do not conform to this rule. For example, an application may read the entrypoint from the ZIP archive comment (`entrypoint = "path"`), use a root-level `main.typ` as an entrypoint, or use the sole `.typ` file at the project root when there is exactly one. An application may also allow the user to select an entrypoint manually. Such behavior does not alter the entrypoint semantics defined by this format.

## Interoperability

The purpose of defining these conventions is to allow different Typst applications to exchange projects without each inventing its own project-container format. Importantly:

- `.typz` identifies the container as a Typst project;
- the archive root is the project root;
- paths inside the archive correspond to project-relative paths;
- entries use only the compression methods defined by this format;
- `typst.toml` at the archive root specifies the project's entrypoint.

## App Support

- [Typesetter](https://codeberg.org/haydn/typesetter/)

## Relationship to Typst

This format is intended as an ecosystem-level convention rather than a replacement for the ordinary Typst project model. The underlying project remains an ordinary collection of files. `.typz` simply provides a single-file representation of that collection.
