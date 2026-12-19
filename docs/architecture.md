# Architecture

## Overview

`chatbot-ui` is a host-independent `egui` UI library for browsing chat sessions, rendering messages, and composing prompts.

## Rendering Pipeline

- `src/message_list.rs` virtualizes the chat transcript and creates one row UI per visible message.
- `src/message.rs` renders each message shell, including author chrome, timestamps, copy actions, and assistant markdown delegation.
- Assistant markdown is rendered through the shared `the-markdown-commons` dependency so parsing and rich-text behavior stay consistent across surfaces.
- The transcript parser tracks activity blocks separately from assistant Markdown. The shared Markdown fence and prose APIs preserve the original code and link targets while the UI lays out only the visible blocks.
- The message-list pager uses checked-in Rust generated from [the Dafny paging model](../proof/Paging.dfy). The native wrapper converts the verified bounded result into ranges consumed by the egui list.

## Selection Behavior

- Inline assistant markdown is rendered as one selectable `egui` layout job per block instead of many sibling labels.
- Link destinations are still resolved from the inline fragment runs, but text selection now operates on the exact dragged character range within that single layout job.
- Hover underlines are painted from the hovered link's galley row geometry, so wrapped filename links stay fully underlined without spilling into trailing plain text or neighboring links.

## Release Packaging

- Cargo uses the immutable revision pinned in the manifest and lockfile. The upstream repository carries its ISC license and third-party notices. [Markdown Commons](https://github.com/mjgil-chatbot/the-markdown-commons)
- CI validates formatting and builds and tests a fresh checkout with the checked-in lockfile.
