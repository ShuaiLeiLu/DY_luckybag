package main

import (
	"crypto/rand"
	"encoding/binary"
	"fmt"
	"math/bits"
	mrand "math/rand/v2"
	"net/url"
	"strings"
	"time"
)

const (
	abogusCustomAlphabet = "Dkdpgh2ZmsQB80/MfvV36XI1R45-WUAlEixNLwoqYTOPuzKFjJnry79HbGcaStCe"
	abogusUAAlphabet     = "ckdp1h4ZKsUB80/Mfvw36XIgR25+WQAlEi7NLboqYTOPuzmFjJnryx9HVGDaStCe"
	msTokenAlphabet      = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-"
)

func buildDouyinMsToken(length int) string {
	if length <= 0 {
		length = 107
	}
	buf := make([]byte, length)
	raw := make([]byte, length)
	_, _ = rand.Read(raw)
	for i := range buf {
		buf[i] = msTokenAlphabet[int(raw[i])%len(msTokenAlphabet)]
	}
	return string(buf)
}

func sm3Digest(data []byte) [32]byte {
	reg := [8]uint32{
		1937774191, 1226093241, 388252375, 3666478592,
		2842636476, 372324522, 3817729613, 2969243214,
	}
	bitLen := uint64(len(data)) * 8
	padded := make([]byte, len(data), len(data)+72)
	copy(padded, data)
	padded = append(padded, 0x80)
	for len(padded)%64 != 56 {
		padded = append(padded, 0)
	}
	var lenBuf [8]byte
	binary.BigEndian.PutUint64(lenBuf[:], bitLen)
	padded = append(padded, lenBuf[:]...)

	var w [132]uint32
	for off := 0; off < len(padded); off += 64 {
		block := padded[off : off+64]
		for i := 0; i < 16; i++ {
			w[i] = binary.BigEndian.Uint32(block[4*i : 4*i+4])
		}
		for i := 16; i < 68; i++ {
			x := w[i-16] ^ w[i-9] ^ bits.RotateLeft32(w[i-3], 15)
			x = x ^ bits.RotateLeft32(x, 15) ^ bits.RotateLeft32(x, 23)
			w[i] = x ^ bits.RotateLeft32(w[i-13], 7) ^ w[i-6]
		}
		for i := 0; i < 64; i++ {
			w[i+68] = w[i] ^ w[i+4]
		}
		v := reg
		for j := 0; j < 64; j++ {
			var tj uint32 = 2055708042
			if j < 16 {
				tj = 2043430169
			}
			ss1 := bits.RotateLeft32(bits.RotateLeft32(v[0], 12)+v[4]+bits.RotateLeft32(tj, j%32), 7)
			ss2 := ss1 ^ bits.RotateLeft32(v[0], 12)
			var ff, gg uint32
			if j < 16 {
				ff = v[0] ^ v[1] ^ v[2]
				gg = v[4] ^ v[5] ^ v[6]
			} else {
				ff = (v[0] & v[1]) | (v[0] & v[2]) | (v[1] & v[2])
				gg = (v[4] & v[5]) | (^v[4] & v[6])
			}
			tt1 := ff + v[3] + ss2 + w[j+68]
			tt2 := gg + v[7] + ss1 + w[j]
			v[3] = v[2]
			v[2] = bits.RotateLeft32(v[1], 9)
			v[1] = v[0]
			v[0] = tt1
			v[7] = v[6]
			v[6] = bits.RotateLeft32(v[5], 19)
			v[5] = v[4]
			v[4] = tt2 ^ bits.RotateLeft32(tt2, 9) ^ bits.RotateLeft32(tt2, 17)
		}
		for i := 0; i < 8; i++ {
			reg[i] ^= v[i]
		}
	}
	var out [32]byte
	for i := 0; i < 8; i++ {
		binary.BigEndian.PutUint32(out[4*i:4*i+4], reg[i])
	}
	return out
}

func abogusInitTable(key []byte) [256]byte {
	var nums [256]byte
	for i := 0; i < 256; i++ {
		nums[i] = byte(255 - i)
	}
	prev := 0
	for i := 0; i < 256; i++ {
		num1 := prev * int(nums[i])
		prev = (num1 + prev + int(key[i%len(key)])) % 256
		nums[i], nums[prev] = nums[prev], nums[i]
	}
	return nums
}

func abogusRC4(table [256]byte, data []byte) []byte {
	n4 := 0
	out := make([]byte, len(data))
	for i, ch := range data {
		n2 := (i + 1) % 256
		n4 = (n4 + int(table[n2])) % 256
		old := table[n2]
		table[n2] = table[n4]
		table[n4] = old
		n7 := (int(table[n2]) + int(old)) % 256
		out[i] = ch ^ table[n7]
	}
	return out
}

func abogusCustomBase64(data []byte, alphabet string) string {
	var out strings.Builder
	out.Grow(((len(data) + 2) / 3) * 4)
	for i := 0; i < len(data); i += 3 {
		rem := len(data) - i
		switch {
		case rem >= 3:
			base := int(data[i])<<16 | int(data[i+1])<<8 | int(data[i+2])
			out.WriteByte(alphabet[(base&0xFC0000)>>18])
			out.WriteByte(alphabet[(base&0x03F000)>>12])
			out.WriteByte(alphabet[(base&0x000FC0)>>6])
			out.WriteByte(alphabet[base&0x3F])
		case rem == 2:
			base := int(data[i])<<16 | int(data[i+1])<<8
			out.WriteByte(alphabet[(base&0xFC0000)>>18])
			out.WriteByte(alphabet[(base&0x03F000)>>12])
			out.WriteByte(alphabet[(base&0x000FC0)>>6])
			out.WriteByte('=')
		case rem == 1:
			base := int(data[i]) << 16
			out.WriteByte(alphabet[(base&0xFC0000)>>18])
			out.WriteByte(alphabet[(base&0x03F000)>>12])
			out.WriteString("==")
		}
	}
	return out.String()
}

type abogusEntropy struct {
	timestamp1 int64
	timestamp2 int64
	nowMs      int64
	nextByte   func(limit int) int
}

func defaultABogusEntropy() abogusEntropy {
	now := time.Now().UnixMilli()
	return abogusEntropy{
		timestamp1: now,
		timestamp2: now - int64(mrand.IntN(10)),
		nowMs:      now,
		nextByte: func(limit int) int {
			if limit <= 1 {
				return 0
			}
			return mrand.IntN(limit)
		},
	}
}

func generateABogus(rawURL, data, userAgent string) string {
	return generateABogusWithEntropy(rawURL, data, userAgent, defaultABogusEntropy())
}

func generateABogusWithEntropy(rawURL, data, userAgent string, ent abogusEntropy) string {
	idx := strings.IndexByte(rawURL, '?')
	params := rawURL[idx+1:] + "dhzx"
	body := data + "dhzx"

	parHash1 := sm3Digest([]byte(params))
	parArr := sm3Digest(parHash1[:])
	dataHash1 := sm3Digest([]byte(body))
	dataArr := sm3Digest(dataHash1[:])

	const uaSalt = 1
	uaTable := abogusInitTable([]byte{0, 1, uaSalt})
	uaEnc := abogusCustomBase64(abogusRC4(uaTable, []byte(userAgent)), abogusUAAlphabet)
	browserArr := sm3Digest([]byte(uaEnc))

	screenStr := "2056|1080|2056|1201|2056|1201|2056|1329|Win32"
	if !strings.Contains(userAgent, "Win") {
		screenStr = "2056|1080|2056|1201|2056|1201|2056|1329|MacIntel"
	}
	numBytes := []byte(screenStr)

	dateTime3 := byte(int32((ent.nowMs - 1721836800000) / 1000 / 60 / 60 / 24 / 14))

	r1 := ent.nextByte(65535)
	r1Lo, r1Hi := byte(r1&255), byte((r1>>8)&255)
	r2Lo := byte(ent.nextByte(240))
	r2Hi := byte((ent.nextByte(255)&77)|2|16|32|128)
	arr0 := [8]byte{
		(r1Lo & 170) | (1 & 85), (r1Lo & 85) | (1 & 170),
		(r1Hi & 170) | (0 & 85), (r1Hi & 85) | (0 & 170),
		(r2Lo & 170) | (1 & 85), (r2Lo & 85) | (1 & 170),
		(r2Hi & 170) | (0 & 85), (r2Hi & 85) | (0 & 170),
	}

	t1 := uint64(ent.timestamp1)
	t2 := uint64(ent.timestamp2)
	lastNumOne := []byte(fmt.Sprintf("%d,", (ent.timestamp1+3)&255))

	var arr [55]byte
	arr[0] = 41
	arr[1] = dateTime3
	arr[2] = 5
	arr[3] = byte((ent.timestamp1 - ent.timestamp2 + 3) & 255)
	arr[4] = byte(t1 & 255)
	arr[5] = byte((t1 >> 8) & 255)
	arr[6] = byte((t1 >> 16) & 255)
	arr[7] = byte((t1 >> 24) & 255)
	arr[8] = byte((t1 >> 32) & 255)
	arr[9] = byte((t1 >> 40) & 255)
	arr[10] = 1
	arr[11] = 0
	arr[12] = 1
	arr[13] = 0
	arr[14] = 1
	arr[15] = 0
	arr[16] = 0
	arr[17] = 0
	arr[18] = uaSalt
	arr[19] = 0
	arr[20] = 0
	arr[21] = 0
	arr[22] = parArr[9]
	arr[23] = parArr[18]
	arr[24] = 3
	arr[25] = parArr[3]
	arr[26] = dataArr[10]
	arr[27] = dataArr[19]
	arr[28] = 4
	arr[29] = dataArr[4]
	arr[30] = browserArr[11]
	arr[31] = browserArr[21]
	arr[32] = 5
	arr[33] = browserArr[5]
	arr[34] = byte(t2 & 255)
	arr[35] = byte((t2 >> 8) & 255)
	arr[36] = byte((t2 >> 16) & 255)
	arr[37] = byte((t2 >> 24) & 255)
	arr[38] = byte((t2 >> 32) & 255)
	arr[39] = byte((t2 >> 40) & 255)
	arr[40] = 3
	const arr32 = 6241
	arr[41] = byte(arr32 & 255)
	arr[42] = byte((arr32 >> 8) & 255)
	arr[43] = 0
	arr[44] = 0
	const arr36 = 6383
	arr[45] = byte(arr36 & 255)
	arr[46] = byte((arr36 >> 8) & 255)
	arr[47] = 0
	arr[48] = 0
	arr[49] = byte(len(numBytes))
	arr[50] = byte(len(numBytes) & 255)
	arr[51] = byte((len(numBytes) >> 8) & 255)
	arr[52] = byte(len(lastNumOne))
	arr[53] = byte(len(lastNumOne) & 255)
	arr[54] = byte((len(lastNumOne) >> 8) & 255)

	var lastNum byte
	for _, b := range arr0 {
		lastNum ^= b
	}
	for i := 0; i < 55; i++ {
		if i == 24 || i == 28 || i == 32 || i == 49 || i == 52 {
			continue
		}
		lastNum ^= arr[i]
	}

	perm := [50]int{
		9, 18, 30, 35, 47, 4, 44, 19, 10, 23,
		12, 40, 25, 42, 3, 22, 38, 21, 5, 45,
		1, 29, 6, 43, 33, 14, 36, 37, 2, 46,
		15, 48, 31, 26, 16, 13, 8, 41, 27, 17,
		39, 20, 11, 0, 34, 7, 50, 51, 53, 54,
	}
	payload := make([]byte, 0, 50+len(numBytes)+len(lastNumOne)+1)
	for _, p := range perm {
		payload = append(payload, arr[p])
	}
	payload = append(payload, numBytes...)
	payload = append(payload, lastNumOne...)
	payload = append(payload, lastNum)

	arr29 := make([]byte, 0, len(arr0)+(len(payload)*4)/3+4)
	arr29 = append(arr29, arr0[:]...)
	for i := 0; i < len(payload); i += 3 {
		if i+2 >= len(payload) {
			arr29 = append(arr29, payload[i:]...)
			break
		}
		rnd := byte(ent.nextByte(1000) & 255)
		a0, a1, a2 := payload[i], payload[i+1], payload[i+2]
		arr29 = append(arr29,
			(rnd&145)|(a0&110),
			(rnd&66)|(a1&189),
			(rnd&44)|(a2&211),
			(a0&145)|(a1&66)|(a2&44),
		)
	}

	topR1 := byte(ent.nextByte(65535) & 255)
	topR2 := byte(ent.nextByte(40))
	topHeader := [4]byte{
		(topR1 & 170) | (3 & 85), (topR1 & 85) | (3 & 170),
		(topR2 & 170) | (82 & 85), (topR2 & 85) | (82 & 170),
	}
	abEncrypted := abogusRC4(abogusInitTable([]byte{211}), arr29)
	garbled := make([]byte, 0, 4+len(abEncrypted))
	garbled = append(garbled, topHeader[:]...)
	garbled = append(garbled, abEncrypted...)
	return abogusCustomBase64(garbled, abogusCustomAlphabet)
}

func signDouyinCollectionURL(baseURL, cookieHeader, userAgent string) string {
	msToken := collectionCookieValue(cookieHeader, "msToken")
	if msToken == "" {
		msToken = buildDouyinMsToken(107)
	}
	sep := "&"
	if !strings.Contains(baseURL, "?") {
		sep = "?"
	}
	unsigned := baseURL + sep + "msToken=" + url.QueryEscape(msToken)
	sig := generateABogus(unsigned, "", userAgent)
	return unsigned + "&a_bogus=" + url.QueryEscape(sig)
}
