import React, {useState, useEffect, useLayoutEffect} from "react";
import { CHANGED_EVENT } from "../../components/LiveEvents";
import apiservice from "../../services/api.service"
import Stack from 'react-bootstrap/Stack';
import Button from 'react-bootstrap/Button';
import { FaRepeat } from "react-icons/fa6";

export default function CodeGenerator() {

  const [code, setCode] = useState("")
  const [error, setError] = useState("")

  const newCode = async () => {
    setCode("")
    const code = await apiservice.getCode()
      .catch(e => {
        setError(e)
      })
    setCode(code)
  }

  useLayoutEffect(() => {
    newCode()
  }, [])

  // a code works once: when a device has used it, show the next one (upstream PR #479)
  useEffect(() => {
    const h = (e) => { if (e.detail && e.detail.kind === "device.paired") newCode() }
    window.addEventListener(CHANGED_EVENT, h)
    return () => window.removeEventListener(CHANGED_EVENT, h)
  }, [])

  if (error) {
    return <div>{error.message}</div>;
  }

  return (
    <>
      <Stack gap={5} style={{alignItems: 'center', marginTop: '15vh'}}>
        <div className="p-2">
          <Button onClick={newCode}>
            <FaRepeat />
          </Button>
        </div>
        <div className="p-2">
          <h1 style={{ letterSpacing: "10px" }}>{code}</h1>
        </div>
      </Stack>
    </>
  );
}
