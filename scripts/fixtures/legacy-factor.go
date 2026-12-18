// Synthetic input for smoke-legacy-users.py; mirror the pinned Go encryptor's wire format.
package main

import (
	"crypto/aes"
	"crypto/cipher"
	"crypto/rand"
	"encoding/base32"
	"encoding/base64"
	"encoding/hex"
	"fmt"
	"io"
	"os"
)

func main() {
	key, seed := make([]byte, 32), make([]byte, 20)
	payment := len(os.Args) == 3 && os.Args[2] == "--payment-config"
	if !payment {
		if _, err := io.ReadFull(os.Stdin, seed); err != nil {
			panic("missing synthetic fixture seed")
		}
	}
	if payment || (len(os.Args) == 3 && os.Args[2] == "--existing-fixture-key") {
		encoded, err := os.ReadFile(os.Args[1])
		if err != nil || len(encoded) != 64 {
			panic("invalid fixture key")
		}
		if _, err := hex.Decode(key, encoded); err != nil {
			panic("invalid fixture key")
		}
	} else {
		if len(os.Args) != 2 {
			panic("expected a new fixture key path")
		}
		if _, err := rand.Read(key); err != nil {
			panic("fixture entropy unavailable")
		}
		f, err := os.OpenFile(os.Args[1], os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0600)
		if err != nil {
			panic("fixture key creation failed")
		}
		if _, err = f.WriteString(hex.EncodeToString(key)); err != nil {
			panic("fixture key write failed")
		}
		if err = f.Close(); err != nil {
			panic("fixture key close failed")
		}
	}
	block, err := aes.NewCipher(key)
	if err != nil {
		panic("fixture cipher init failed")
	}
	gcm, err := cipher.NewGCM(block)
	if err != nil {
		panic("fixture GCM init failed")
	}
	nonce := make([]byte, gcm.NonceSize())
	if _, err := rand.Read(nonce); err != nil {
		panic("fixture entropy unavailable")
	}
	if payment {
		data, err := io.ReadAll(io.LimitReader(os.Stdin, 2048))
		if err != nil || len(data) == 2048 {
			panic("invalid synthetic config")
		}
		sealed := gcm.Seal(nil, nonce, data, nil)
		end := len(sealed) - gcm.Overhead()
		fmt.Printf("%s:%s:%s", base64.StdEncoding.EncodeToString(nonce), base64.StdEncoding.EncodeToString(sealed[end:]), base64.StdEncoding.EncodeToString(sealed[:end]))
		return
	}
	encoded := base32.StdEncoding.EncodeToString(seed)
	// Only the authenticated ciphertext goes to the harness, never the seed or key.
	fmt.Print(base64.StdEncoding.EncodeToString(gcm.Seal(nonce, nonce, []byte(encoded), nil)))
}
