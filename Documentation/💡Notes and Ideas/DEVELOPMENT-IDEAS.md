# Development ideas in PLUGIN.MILAN

← [Notes and Ideas](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

These are directions that the code and its history show. This page holds no to-do list. Roadmap items live only in the monorepo `roadmap.htm`.

## The broker is optional for diagnosis

`avdecc-probe` answers one question with no broker: is there an AVDECC device on this network?

## Discovery and control stay apart

The only write is IDENTIFY, in a command-line tool that a person runs. The agent never sends it.

## A golden frame pins the document

`vectors/device_document.json` holds the input frame and the output document together. A change to either fails a test.

## Say what ADP cannot say

Channel counts and Milan status need a later question (AEM and MVU). The document says what was heard and marks what was not asked.

*Part of APK.audio. MIT Licence.*
