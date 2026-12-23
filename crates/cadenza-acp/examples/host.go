// Another program that drives a Cadenza session, without a terminal. It has an agent do one thing
// after another, and prints what was applied of its policy, what the agent said, and how each turn
// ended.
//
//	go run host.go claude "What is this project?"
package main

import (
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"os/exec"
	"sync"
	"time"
)

type object = map[string]any

// failure is a call that came to nothing. The reason is a word for the program, and the message is
// for people.
type failure struct {
	Message string
	Data    struct{ Reason string }
}

func (f *failure) Error() string { return fmt.Sprintf("%s (%s)", f.Message, f.Data.Reason) }

// message is what Cadenza says: the answer to a call, or something that happened.
type message struct {
	ID     int
	Result json.RawMessage
	Error  *failure
	Method string
	Params struct {
		Turn                    int
		State, Ending, By, Text string
		Request, To             string
		Options                 []struct{ ID, Effect string }
	}
}

type session struct {
	input   io.Writer
	output  *json.Decoder
	effect  string // what every permission is answered with
	writing sync.Mutex
	calls   int
	told    []message
}

func (s *session) send(method string, params object) (int, error) {
	s.writing.Lock()
	defer s.writing.Unlock()
	s.calls++
	call := object{"jsonrpc": "2.0", "id": s.calls, "method": method, "params": params}
	return s.calls, json.NewEncoder(s.input).Encode(call)
}

// read gives the next message. A request is answered right away: one can come before start is.
func (s *session) read() (told message, err error) {
	if err = s.output.Decode(&told); err != nil || told.Method != "request" || told.Params.To != "host" {
		return told, err
	}
	// A real host decides by what it is asked. Without an option the answer is no.
	answer := object{"request": told.Params.Request}
	for _, option := range told.Params.Options {
		if option.Effect == s.effect {
			answer["option"] = option.ID
		}
	}
	_, err = s.send("answer", answer)
	return told, err
}

// call puts the result in the value that result points to. What is told until it comes is kept.
func (s *session) call(method string, params object, result any) error {
	id, err := s.send(method, params)
	for err == nil {
		var told message
		if told, err = s.read(); err != nil {
			break
		}
		switch {
		case told.Method != "":
			s.told = append(s.told, told)
		case told.ID == id && told.Error != nil:
			return told.Error
		case told.ID == id:
			return json.Unmarshal(told.Result, result)
		}
	}
	return err
}

func (s *session) next() (told message, err error) {
	if len(s.told) == 0 {
		return s.read()
	}
	told, s.told = s.told[0], s.told[1:]
	return told, nil
}

// do has the agent do text, for limit at most. It gives what the agent said, and the ending.
func (s *session) do(text string, limit time.Duration) (said, ending string, err error) {
	var begun struct{ Turn int }
	if err = s.call("prompt", object{"text": text}, &begun); err != nil {
		return
	}
	stop := time.AfterFunc(limit, func() { s.send("cancel", object{}) })
	defer stop.Stop()
	for {
		told, err := s.next()
		happened := told.Params
		switch {
		case err != nil:
			return said, "", err
		case happened.Turn != begun.Turn:
		case told.Method == "message" && happened.By == "agent":
			said += happened.Text
		case told.Method == "turn" && happened.State == "ended":
			return said, happened.Ending, nil
		}
	}
}

func (s *session) run(agent object, prompts []string, limit time.Duration) (finished bool, err error) {
	cwd, err := os.Getwd()
	if err != nil {
		return false, err
	}
	var begun struct {
		Applied []struct{ Requirement, Source string }
	}
	err = s.call("start", object{
		"protocol": 1,
		"agent":    agent,
		"cwd":      cwd,
		"policy": object{
			"effort":   object{"value": "low", "need": "preferred"},
			"commands": object{"allow": []string{}},
			"requests": object{"permissions": "host", "forms": "refuse"},
		},
	}, &begun)
	if err != nil {
		return false, err
	}
	// Nothing has reached the model yet. A host that is not content with this closes instead.
	for _, part := range begun.Applied {
		fmt.Printf("%s: %s\n", part.Requirement, part.Source)
	}
	if err = s.call("release", object{}, &object{}); err != nil {
		return false, err
	}
	finished = true
	for _, prompt := range prompts {
		said, ending, err := s.do(prompt, limit)
		if err != nil {
			return false, err
		}
		fmt.Printf("%s\n[%s]\n", said, ending)
		finished = finished && ending == "finished"
	}
	return finished, s.call("close", object{}, &object{})
}

func main() {
	command := flag.Bool("command", false, "start the agent by this command")
	allow := flag.Bool("allow", false, "allow what the agent asks for, each time")
	limit := flag.Float64("limit", 600, "stop a turn that takes longer, in seconds")
	program := flag.String("cadenza", "cadenza-acp", "the program itself")
	flag.Parse()

	cadenza := exec.Command(*program, "--headless")
	cadenza.Stderr = os.Stderr
	input, inputErr := cadenza.StdinPipe()
	output, outputErr := cadenza.StdoutPipe()
	if err := errors.Join(inputErr, outputErr, cadenza.Start()); err != nil {
		panic(err)
	}
	s := session{input: input, output: json.NewDecoder(output), effect: "reject_once"}
	if *allow {
		s.effect = "allow_once"
	}
	agent := object{"name": flag.Arg(0)}
	if *command {
		agent = object{"command": flag.Arg(0)}
	}
	finished, err := s.run(agent, flag.Args()[1:], time.Duration(*limit*float64(time.Second)))
	if refused := (*failure)(nil); errors.As(err, &refused) {
		fmt.Printf("%s\n[failed]\n", refused)
	} else if err != nil {
		panic(err)
	}
	// Its own ending says less than the turns have said.
	cadenza.Wait()
	if !finished {
		os.Exit(1)
	}
}
