package main

import "testing"

func TestSharedLiveLotteryBatchID(t *testing.T) {
	id := func(value int64) *int64 { return &value }
	tests := []struct {
		name  string
		tasks []liveLotteryTask
		want  *int64
	}{
		{name: "empty"},
		{name: "unbatched", tasks: []liveLotteryTask{{ID: 1}}},
		{name: "one batch", tasks: []liveLotteryTask{{ID: 1, BatchID: id(7)}}, want: id(7)},
		{name: "same batch", tasks: []liveLotteryTask{{ID: 1, BatchID: id(7)}, {ID: 2, BatchID: id(7)}}, want: id(7)},
		{name: "multiple batches", tasks: []liveLotteryTask{{ID: 1, BatchID: id(7)}, {ID: 2, BatchID: id(8)}}},
		{name: "mixed unbatched", tasks: []liveLotteryTask{{ID: 1, BatchID: id(7)}, {ID: 2}}},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			got := sharedLiveLotteryBatchID(test.tasks)
			if (got == nil) != (test.want == nil) || got != nil && *got != *test.want {
				t.Fatalf("sharedLiveLotteryBatchID() = %v, want %v", got, test.want)
			}
		})
	}
}
