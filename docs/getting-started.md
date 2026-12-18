# Getting started

Pitlane makes heavy commands take turns on one machine. Put `pitlane run --` in front of a command, and it waits until no other Pitlane-wrapped command is running, then runs exactly as it would have without Pitlane. Commands without the prefix are unaffected.

[Install Pitlane](install.md) first, then check the installation:

```sh
pitlane doctor
```

## Take turns

Try the [two-terminal demo](../README.md#try-it-in-two-terminals) or run these in two shells as the same user. Start the second while the first is sleeping.

```sh
# Terminal 1
pitlane run --label build -- sleep 20

# Terminal 2
pitlane run --label tests -- echo done
```

Terminal 2 prints `waiting` on stderr, then `acquired` and finally `done`. A free lane adds no output. Arguments, working directory, terminal and exit status pass through. Use `pitlane -- <command>` for the short form.

## See who is running

From another prompt, try `pitlane status` while the second command waits.

Each row shows a label, the base name of the working directory and how long the run has been running or waiting. The label defaults to the program name. Set a clearer one with `--label`:

```sh
pitlane run --label "api tests" -- cargo test
```

`pitlane watch` keeps the view on screen. `pitlane status --json` prints the same information for scripts and agents.

## Don't wait forever

```sh
pitlane run --timeout 10m -- pnpm test   # give up after waiting 10 minutes
pitlane run --no-wait -- pnpm test       # give up at once if busy
```

Both exit 75 without running the command if they don't get a turn. The timeout covers only the wait, never the command.

## Separate lanes

Everything shares the `default` lane unless you name another. Commands on different lanes can run at the same time:

```sh
pitlane run --lane database -- ./reset-test-db.sh
```

Use the same lane names in every project that should coordinate.

## Next steps

- Add Pitlane to a project's test and build commands with the [integration guide](integration.md).
- Read the [CLI contract](cli.md) for exact behavior, exit codes and limits.
- If something looks wrong, see [troubleshooting](troubleshooting.md).
