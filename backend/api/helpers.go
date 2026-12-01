package main

import (
	"fmt"
	"strconv"
)

func readID(value any) (int64, bool) {
	id, err := strconv.ParseInt(fmt.Sprint(value), 10, 64)
	return id, err == nil && id > 0
}
