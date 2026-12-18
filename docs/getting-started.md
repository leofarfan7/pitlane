# Getting started

Pitlane makes heavy commands take turns on one machine. Put `pitlane run --` in front of a command, and it waits until no other Pitlane-wrapped command is running, then runs exactly as it would have without Pitlane. Commands without the prefix are unaffected.

[Install Pitlane](install.md) first, then check the installation:

```sh
pitlane doctor
```

## Take turns

Open two terminals, in any directories or repositories:

```sh
# Terminal 1
pitlane run -- sleep 20

# Terminal 2
pitlane run -- echo done
```

Terminal 2 prints a `waiting` line on stderr, then `acquired` when the first command finishes, and then runs `echo done`. When the lane is free Pitlane prints nothing, so wrapped commands look and behave as before: same arguments, working directory, environment, terminal, output and exit status.

`pitlane -- <command>` is a short form of `pitlane run -- <command>`.

## See who is running

```sh
pitlane status
```

```text
Pitlane • default

RUNNING
● sleep      api        00:07

WAITING
1 echo       web        00:03
```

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
