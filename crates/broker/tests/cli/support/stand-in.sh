#!/bin/sh
# Stands in for `forge-broker` in the tests of the adapters: notes its arguments, then does what
# the test says.
echo "$*" >>"$STAND_IN/calls"
. "$STAND_IN/then"
