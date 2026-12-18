// Overlay for the pinned Go server package. Enumerates registrations without running handlers.
package server

import (
	"encoding/json"
	"os"
	"testing"

	"github.com/AsukaCC/EasySub2api/internal/config"
	"github.com/AsukaCC/EasySub2api/internal/handler"
	"github.com/AsukaCC/EasySub2api/internal/setup"
	"github.com/gin-gonic/gin"
)

func TestEasyApiRouteInventory(t *testing.T) {
	gin.SetMode(gin.TestMode)
	standard := gin.New()
	handlers := &handler.Handlers{
		Admin: &handler.AdminHandlers{}, MCPOAuth: &handler.MCPOAuthHandler{},
		AsyncImage: handler.NewAsyncImageHandler(nil, nil),
	}
	// Collect only method and path, without executing middleware or application services.
	noRequest := func(*gin.Context) { panic("inventory should never execute a handler") }
	registerRoutes(standard, handlers, noRequest, noRequest, noRequest, noRequest, noRequest, noRequest,
		nil, nil, nil, nil, nil, &config.Config{}, nil)
	installer := gin.New()
	setup.RegisterRoutes(installer)
	result := make(map[string][][2]string)
	for scope, engine := range map[string]*gin.Engine{"installed": standard, "setup": installer} {
		for _, route := range engine.Routes() {
			result[scope] = append(result[scope], [2]string{route.Method, route.Path})
		}
	}
	data, err := json.Marshal(result)
	if err != nil {
		t.Fatal(err)
	}
	if err = os.WriteFile(os.Getenv("EASYAPI_ROUTE_INVENTORY"), data, 0600); err != nil {
		t.Fatal(err)
	}
}
