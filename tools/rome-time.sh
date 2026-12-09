#!/usr/bin/env bash
# Is it the right one of the two UTC schedules of a workflow, for an hour
# of Rome? GitHub's schedules are in UTC, and Rome is UTC+1 in winter and
# UTC+2 in summer: a workflow that must start at 22:00 in Rome has two
# schedules, 21:00 UTC and 20:00 UTC, and only the one that matches today's
# offset goes on.
#
#   tools/rome-time.sh '<cron of the run>' <hour in Rome>
#
# Exit code 0 for the right one, 1 for the other. Delays of GitHub's
# scheduler do not matter: the offset is the same all day long.
set -euo pipefail
cron=${1:?cron}
want=${2:?hour}
hour=$(awk '{print $2}' <<< "$cron")
offset=$(TZ=Europe/Rome date +%z)        # +0100 or +0200
offset=$(( 10#${offset:1:2} ))
(( (10#$hour + offset) % 24 == 10#$want ))
