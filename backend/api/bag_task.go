package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"time"

	"github.com/jackc/pgx/v5"
)

type localBagRestTemplate struct {
	ID     int64           `json:"id,omitempty"`
	Name   string          `json:"name"`
	Config json.RawMessage `json:"config"`
}

func loadLocalRestTemplate(ctx context.Context, db templateReferenceReader, username string, config map[string]any) (*localBagRestTemplate, error) {
	mode, _ := config["cycleRestType"].(map[string]any)
	reference := restTemplateReference(config)
	if bagJSONNumber(mode["value"]) != 3 || reference == "" {
		return nil, nil
	}
	id, _ := readID(reference)
	var template localBagRestTemplate
	err := db.QueryRow(ctx, "select t.id,t.name,t.payload "+resolveTemplateReferenceSQL, username, reference, id).
		Scan(&template.ID, &template.Name, &template.Config)
	if errors.Is(err, pgx.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	template.Config, err = normalizeLegacyTaskTemplate(template.Config, template.Name == "原有配置")
	if err != nil {
		return nil, err
	}
	if _, err := decodeLocalBagConfig(template.Config); err != nil {
		return nil, nil
	}
	return &template, nil
}

func decodeLocalBagConfig(raw json.RawMessage) (map[string]any, error) {
	var config map[string]any
	decoder := json.NewDecoder(bytes.NewReader(raw))
	decoder.UseNumber()
	if err := decoder.Decode(&config); err != nil {
		return nil, err
	}
	if config == nil {
		return nil, errors.New("missing task configuration")
	}
	return config, nil
}

func localBagRestDuration(config map[string]any, reason string) time.Duration {
	value, _ := localBagRestSetting(config, reason)
	return value
}

func localBagRestSetting(config map[string]any, reason string) (time.Duration, bool) {
	field := map[string]string{
		"duration": "cycleSingleAccountDurationRest", "participation": "cycleParticipationCountRest",
		"winCount": "cycleWinStopRest", "noWinCount": "cycleNoWinCountRest",
	}[reason]
	rest, configured := config[field].(map[string]any)
	minutes, valid := optionalBagRangeNumber(rest["value"])
	if !bagJSONTruthy(rest["enabled"]) || !valid || minutes <= 0 {
		return 0, configured
	}
	// Use whole milliseconds, the unit used by the original deadline.
	const maxMillis = (1<<63 - 1) / int64(time.Millisecond)
	millis := min(float64(maxMillis), minutes*float64(time.Minute/time.Millisecond))
	return time.Duration(millis) * time.Millisecond, true
}
